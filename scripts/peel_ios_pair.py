#!/usr/bin/env python3
"""Test a real pinned pairing and rollback on a new, disposable simulator."""
import argparse
import json
import os
from pathlib import Path
import select
import shutil
import signal
import subprocess
import tempfile

from peel_ios import ROOT, simctl
from peel_ios_visual import IOS, build
from peel_visual import compare


def check(uid, flow, offer, directory, *, task_host=""):
    # All data comes from the loopback fixture. Never read the Mac clipboard.
    env = dict(os.environ, MAESTRO_CLI_NO_ANALYTICS="1", MAESTRO_DISABLE_UPDATE_CHECK="true",
               MAESTRO_BRUHS_OFFER=offer, MAESTRO_TASK_HOST=task_host)
    command = ["maestro", "--device", uid, "test", str(flow)]
    result = subprocess.run(command, env=env, cwd=directory, capture_output=True,
                            text=True, timeout=480)
    if result.returncode:
        simctl("io", uid, "screenshot", str(directory / "failure.png"))
        log = result.stdout + result.stderr
        if offer:
            log = log.replace(offer, "[local offer]")
        raise RuntimeError(log[-2200:])
    print(f"Passed {flow.name}", flush=True)


def task_round_trip(uid, identifier, reader, shipping, output, fixture):
    from http.client import HTTPConnection
    from urllib.parse import urlsplit
    from uuid import UUID

    def field(prefix):
        value = fixture.stdout.readline().strip()
        if not value.startswith(prefix):
            raise RuntimeError("Missing synthetic task fixture")
        return value.removeprefix(prefix)

    origin = field("Task host ")
    owner = str(UUID(field("Fixture owner ")))
    guest = str(UUID(field("Fixture guest ")))
    address = urlsplit(origin)
    if address.hostname != "127.0.0.1" or address.scheme != "http" or not address.port:
        raise RuntimeError("Task fixture must run on loopback")

    def snapshot():
        client = HTTPConnection("127.0.0.1", address.port, timeout=5)
        try:
            client.request("GET", "/api/tasks", headers={"Authorization": "Bearer " + owner})
            response = client.getresponse()
            if response.status != 200:
                raise RuntimeError("Task fixture unavailable")
            return json.load(response)["tasks"]
        finally:
            client.close()

    check(uid, IOS / "maestro/peel-tasks.yaml", owner, output, task_host=origin)
    if [item["id"] for item in snapshot()[0]["approvals"]] != ["first"]:
        raise RuntimeError("Expected only the second task approval to be resolved")
    simctl("install", uid, str(shipping))
    rollback = output / "tasks-rollback.yaml"
    rollback.write_text(f"""appId: {identifier}
---
- launchApp
- assertVisible: "I checked the host"
- assertVisible: ".*Review task.*"
- stopApp
""")
    check(uid, rollback, "", output)
    simctl("install", uid, str(reader))
    check(uid, IOS / "maestro/peel-tasks-return.yaml", "", output)
    before = snapshot()
    if len(before) != 2 or before[1]["title"] != "Orchard review" or before[1]["messages"][0]["text"] != "Check the orchard":
        raise RuntimeError("Missing task or duplicated command after reconnect")
    check(uid, IOS / "maestro/peel-tasks-guest.yaml", guest, output, task_host=origin)
    if before != snapshot():
        raise RuntimeError("Guest proposal changed owner task state")
    print("Verified interrupted delivery, rollback, owner creation and guest isolation", flush=True)


def review_pairing_links(uid, identifier, output):
    from urllib.parse import urlencode
    plain = output / "link-plain.yaml"
    plain.write_text(f"""appId: {identifier}
---
- launchApp
- assertVisible:
    id: "paste"
- stopApp
""")
    check(uid, plain, "", output)
    for state, port in (("cold", 7411), ("warm", 7412)):
        address = f"https://localhost:{port}/#pair=" + "s" * 43
        simctl("openurl", uid, "bruhs://pair?" + urlencode({"url": address}))
        flow = output / f"link-{state}.yaml"
        flow.write_text(f"""appId: {identifier}
---
- tapOn:
    text: "Open"
    optional: true
- extendedWaitUntil:
    visible: "Pair with this computer[?]"
    timeout: 10000
- assertVisible: ".*localhost:{port}.*"
- assertNotVisible: ".*#pair=.*"
- tapOn:
    id: "back"
- assertVisible:
    id: "paste"
""")
        check(uid, flow, "", output)


def inbox(uid, output, build_name):
    # Drive both apps through the same shipping selectors. Stop before the
    # first pasteboard write. The simulator may share the Mac clipboard.
    source = (IOS / "maestro/inbox.yaml").read_text()
    header, actions = source.split("- launchApp\n", 1)
    before, _ = actions.split('- tapOn: "Copy diff page"\n', 1)
    after = '- tapOn: "Back"\n- tapOn: "Back"\n'
    # Restore the same starting preference for the next installation.
    reset = """- tapOn: "Settings"
- tapOn: "Default model, Sonnet 4.6"
- tapOn: "Use Computer default"
- assertVisible: "Default model, Computer default"
- tapOn: "Threads"
"""
    flow = output / f"{build_name}-inbox.yaml"
    flow.write_text(header + before + after + reset)
    check(uid, flow, "", output)


def tablet_switch(uid, output, identifier, build_name):
    # Match the accessible row (with project), then the exact detail title.
    # Both remain on screen while switching on a wide display.
    flow = output / f"{build_name}-switch.yaml"
    flow.write_text(f"""appId: {identifier}
---
- assertVisible: ".*Where do I change access.*Message actions.*"
- tapOn: "Review the navigation changes,.*"
- assertVisible: "Review the navigation changes"
- assertNotVisible: ".*Where do I change access.*Message actions.*"
- assertVisible: "Message Bruhs"
- waitForAnimationToEnd
""")
    check(uid, flow, "", output)
    simctl("io", uid, "screenshot", str(output / f"{build_name}-empty.png"))
    back = output / f"{build_name}-return.yaml"
    back.write_text(f"""appId: {identifier}
---
- assertVisible: "What should we build.*"
- assertVisible: "Thread model, Cursor"
- tapOn: "Check phone access,.*"
- assertVisible: "Check phone access"
- assertVisible: ".*Where do I change access.*Message actions.*"
- assertVisible: "Message Bruhs"
""")
    check(uid, back, "", output)


def message_actions(uid, output, identifier, build_name):
    # Exercise the same message in both apps. Leave the system clipboard alone
    # and remove the synthetic quote before the next installation.
    flow = output / f"{build_name}-messages.yaml"
    flow.write_text(f"""appId: {identifier}
---
- tapOn: ".*Where do I change access.*Message actions.*"
- assertVisible: "Copy message"
- tapOn: "Quote message"
- assertNotVisible: "Copy message"
- assertVisible: "(?s).*> Where do I change access.*"
- eraseText: 50
- assertVisible: "Message Bruhs"
""")
    check(uid, flow, "", output)


def full_message(uid, output, identifier, build_name):
    flow = output / f"{build_name}-pages.yaml"
    flow.write_text(f"""appId: {identifier}
---
- tapOn: "Full message 3"
- assertVisible: "Full message"
- assertVisible: "(?s).*Earlier question.*"
- tapOn: "Next page"
- assertVisible: "(?s).*Where do I change access.*"
- assertNotVisible: "(?s).*Earlier question.*"
- tapOn: "Previous page"
- assertVisible: "(?s).*Earlier question.*"
- assertNotVisible: "(?s).*Where do I change access.*"
- tapOn: "Back"
- assertVisible: "Full message 3"
""")
    check(uid, flow, "", output)


def approval(uid, output, identifier, build_name):
    flow = output / f"{build_name}-approval.yaml"
    review = f"""appId: {identifier}
---
- assertVisible: "(?i)approval requested"
- assertVisible: "(?s).*Review file.*"
- assertVisible: "(?s).*notes[.]txt.*"
- assertVisible: "Allow"
- assertVisible: "Deny"
"""
    # Both installations must see the very same pending request. Only the
    # last one consumes it, on the disposable synthetic host.
    if build_name == "peel":
        review += """- tapOn: "Deny"
- assertNotVisible: "Deny"
- assertNotVisible: "(?i)approval requested"
- assertVisible: "Message Bruhs"
"""
    flow.write_text(review)
    check(uid, flow, "", output)


def question(uid, output, identifier, build_name, *, preview=False, photo=False):
    flow = output / f"{build_name}-question.yaml"
    steps = f"""appId: {identifier}
---
- assertVisible: "(?s).*Which build did you verify[?].*"
- assertVisible: ".*Simulator.*"
- assertVisible: ".*Device.*"
- assertVisible: "Your answer"
- assertVisible: "Attach file for question 1"
- assertVisible: "Attach photo for question 1"
- assertVisible: "Submit answers"
- assertVisible: "Skip question"
- tapOn: ".*Simulator.*"
"""
    if preview:
        steps += """- tapOn: "Build notes"
- assertVisible: "Preview"
- assertVisible: "(?s).*Simulator build passed locally[.].*"
- tapOn: "Back"
- assertVisible: "Your answer"
"""
    if photo:
        # Use only a screenshot from this disposable simulator.
        simctl("addmedia", uid, str(output / "peel-thread.png"))
        steps += """- tapOn: "Attach photo for question 1"
- waitForAnimationToEnd
- tapOn: "Screenshot, [^,]+, [^,]+"
- extendedWaitUntil:
    visible: "Remove photo[.]jpg"
    timeout: 20000
"""
    if build_name == "peel":
        steps += """- tapOn: "Your answer"
- inputText: "Local"
- assertVisible: "Local"
- assertVisible: "(?s).*Which build did you verify[?].*"
"""
        if photo or preview:
            # Drag in the question pane to dismiss the software keyboard.
            # iOS can report offscreen actions as visible to accessibility.
            steps += """- swipe:
    start: 90%, 42%
    end: 90%, 16%
    duration: 450
- waitForAnimationToEnd
- assertVisible: "Local"
"""
        steps += """- tapOn: "Submit answers"
- assertNotVisible: "Submit answers"
- assertNotVisible: "(?s).*Which build did you verify[?].*"
- assertVisible: "Message Bruhs"
"""
    flow.write_text(steps)
    check(uid, flow, "", output)


def queue_reply(uid, output, identifier, fixture, client, text, *, remove=False):
    """Record an unsent reply in the test keychain while the fixture is offline."""
    flow = output / f"{client}-queue.yaml"
    # Shipping inherits the draft from the removal check. Do not erase
    # or retype it. Check the exact text after switching clients.
    prepare = f"""- tapOn: "Message Bruhs"
- inputText: "{text}"
- tapOn: "Thread options"
- tapOn: "Refresh"
""" if client.startswith("peel") else f'- assertVisible: "{text}"\n'
    # The shipping hint is painted but absent from its accessibility tree.
    hint = ('- assertVisible: "Queued replies send when the connection is ready."\n'
            if client.startswith("peel") else "")
    flow.write_text(f"""appId: {identifier}
---
{prepare}- extendedWaitUntil:
    visible: "Queue reply"
    timeout: 60000
- tapOn: "Queue reply"
- assertVisible: "Queued"
- assertVisible: "Remove from outbox"
- assertVisible: "{text}"
{hint}- waitForAnimationToEnd
""")
    # Suspend only the synthetic desktop. Its TLS identity, grant, broker
    # and listener survive. Never change the machine's network settings.
    fixture.send_signal(signal.SIGSTOP)
    try:
        check(uid, flow, "", output)
        simctl("io", uid, "screenshot", str(output / f"{client}-queued.png"))
        if remove:
            cancel = output / "remove.yaml"
            cancel.write_text(f"""appId: {identifier}
---
- extendedWaitUntil:
    visible:
      text: "Remove from outbox"
      enabled: true
    timeout: 40000
- tapOn: "Remove from outbox"
- assertNotVisible: "Remove from outbox"
- assertVisible: "{text}"
- waitForAnimationToEnd
""")
            check(uid, cancel, "", output)
        simctl("terminate", uid, identifier)
    finally:
        fixture.send_signal(signal.SIGCONT)


def confirm_reply(uid, output, identifier, client, reply):
    flow = output / f"{client}-delivery.yaml"
    flow.write_text(f"""appId: {identifier}
---
- extendedWaitUntil:
    visible: "(?s).*{reply}.*"
    timeout: 40000
- assertNotVisible: "Queued"
- assertNotVisible: "Remove from outbox"
""")
    check(uid, flow, "", output)
    simctl("io", uid, "screenshot", str(output / f"{client}-delivered.png"))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--tablet", action="store_true",
                        help="Compare the wide conversation and thread sidebar on iPad")
    parser.add_argument("--inbox", action="store_true", help="Exercise the multi-project catalog")
    parser.add_argument("--actions", action="store_true", help="Test command delivery to the synthetic host")
    parser.add_argument("--relay", action="store_true", help="Check private settings across renderer changes without contacting a relay")
    parser.add_argument("--console", action="store_true", help="Test transient input on a synthetic terminal")
    parser.add_argument("--review", action="store_true", help="Test the read-only terminal and simulated PR checkout")
    parser.add_argument("--links", action="store_true", help="Review synthetic cold and warm pairing URLs")
    parser.add_argument("--outbox", action="store_true", help="Transfer offline replies between both builds")
    parser.add_argument("--messages", action="store_true", help="Compare message actions without sending")
    parser.add_argument("--pages", action="store_true", help="Read a partial message in both directions")
    parser.add_argument("--approval", action="store_true", help="Review and deny a synthetic tool request")
    parser.add_argument("--question", action="store_true", help="Answer a follow-up on the synthetic host")
    parser.add_argument("--question-photo", action="store_true", help="Include a simulator screenshot in the follow-up")
    parser.add_argument("--question-preview", action="store_true", help="Open a project preview in both clients")
    parser.add_argument("--tasks", action="store_true", help="Check task owner and guest roles across rollback")
    args = parser.parse_args()
    if args.relay and any(value for name, value in vars(args).items() if name != "relay"):
        parser.error("Run the relay settings check on its own clean simulator")
    if args.tasks and any(value for name, value in vars(args).items() if name != "tasks"):
        parser.error("Run the task round trip on a fresh host")
    if args.console and any(value for name, value in vars(args).items() if name not in {"links", "console"}):
        parser.error("Run terminal input with a fresh fixture")
    if args.review and any(value for name, value in vars(args).items() if name not in {"links", "review"}):
        parser.error("Run the terminal and PR review with a fresh project")
    if args.outbox and any(value for name, value in vars(args).items() if name != "outbox"):
        parser.error("Run the outbox round trip on its own empty fixture")
    if args.question_photo or args.question_preview:
        args.question = True
    compare_thread = args.tablet or args.outbox or args.actions or args.messages or args.pages or args.approval or args.question
    if not shutil.which("maestro"):
        raise SystemExit("Install Maestro and add its bin directory to PATH")
    metadata = subprocess.check_output(
        ["cargo", "metadata", "--locked", "--no-deps", "--format-version", "1"], cwd=ROOT,
    )
    target = Path(json.loads(metadata)["target_directory"])
    if not args.relay:
        subprocess.run(["cargo", "build", "--locked", "-p", "bruhs-core", "--example",
                        "mobile_companion_host"], cwd=ROOT, check=True)
    output = Path(tempfile.mkdtemp(dir=target, prefix="peel-ios-pair-"))
    print(output, flush=True)
    with tempfile.TemporaryDirectory(prefix="peel-pair-apps-") as tmp:
        reader, identifier = build(Path(tmp), target, True,
                                   actions=args.relay or args.console or args.tasks or args.review or args.links or args.tablet or args.outbox or args.actions or args.messages or args.approval or args.question)
        shipping, reference = build(Path(tmp), target, False)
        if identifier != reference:
            raise RuntimeError("The two companions must share a bundle identifier")
        device = "iPad-Pro-11-inch-M5-12GB" if args.tablet else "iPhone-17"
        uid = simctl("create", "Peel pairing", f"com.apple.CoreSimulator.SimDeviceType.{device}",
                     "com.apple.CoreSimulator.SimRuntime.iOS-26-5")
        try:
            simctl("bootstatus", uid, "-b", timeout=240)
            simctl("status_bar", uid, "override", "--time", "9:41")
            simctl("install", uid, str(reader))
            if args.relay:
                check(uid, IOS / "maestro/peel-relay.yaml", "s" * 64, output)
                simctl("install", uid, str(shipping))
                check(uid, IOS / "maestro/relay-rollback.yaml", "", output)
                simctl("install", uid, str(reader))
                check(uid, IOS / "maestro/peel-relay-return.yaml", "", output)
                return
            if args.links:
                review_pairing_links(uid, identifier, output)
            host = target / "debug/examples/mobile_companion_host"
            fixture_args = [host, "--pinned", "--conversation"]
            if args.tasks:
                fixture_args.append("--interrupt-first-task")
            if args.console:
                fixture_args.append("--console")
            if args.review:
                fixture_args.append("--review")
            if args.inbox or args.tablet:
                fixture_args.append("--inbox")
            if args.pages:
                fixture_args.append("--pages")
            if args.question:
                fixture_args.append("--question")
            if args.question_preview:
                fixture_args.append("--question-preview")
            if args.question_photo:
                fixture_args.append("--question-photo")
            if args.approval:
                fixture_args.append("--approval")
            with subprocess.Popen(fixture_args, stdout=subprocess.PIPE,
                                  text=True, cwd=tmp, env=dict(os.environ, TMPDIR=tmp)) as fixture:
                try:
                    offer = fixture.stdout.readline().strip()
                    if not offer.startswith("https://localhost:") or "#pair=" not in offer:
                        raise RuntimeError("Expected a loopback fixture pairing link")
                    if args.tasks:
                        task_round_trip(uid, identifier, reader, shipping, output, fixture)
                        return
                    check(uid, IOS / "maestro/peel-pair.yaml", offer, output)
                    sample = "From the shipping app"
                    if args.outbox:
                        start = output / "open-thread.yaml"
                        start.write_text(f"""appId: {identifier}
---
- tapOn: ".*Check phone access.*"
- assertVisible: "Message Bruhs"
""")
                        check(uid, start, "", output)
                        queue_reply(uid, output, identifier, fixture, "peel-sample", sample, remove=True)
                    else:
                        subprocess.run(["xcrun", "simctl", "terminate", uid, identifier], check=False)
                    simctl("install", uid, str(shipping))
                    rollback = Path(tmp) / "rollback.yaml"
                    rollback.write_text(f"""appId: {identifier}
---
- launchApp
- extendedWaitUntil:
    visible: ".*Check phone access.*"
    timeout: 20000
""")
                    check(uid, rollback, "", output)
                    simctl("io", uid, "screenshot", str(output / "rollback.png"))
                    if args.inbox:
                        inbox(uid, output, "shipping")
                    if compare_thread:
                        reference_flow = Path(tmp) / "reference-thread.yaml"
                        reference_flow.write_text(f"""appId: {identifier}
---
- tapOn: ".*Check phone access.*"
- assertVisible: "Message Bruhs"
- waitForAnimationToEnd
""")
                        check(uid, reference_flow, "", output)
                        simctl("io", uid, "screenshot", str(output / "shipping-thread.png"))
                        if args.tablet:
                            tablet_switch(uid, output, identifier, "shipping")
                        if args.approval:
                            approval(uid, output, identifier, "shipping")
                        if args.question:
                            question(uid, output, identifier, "shipping", preview=args.question_preview)
                        if args.pages:
                            full_message(uid, output, identifier, "shipping")
                        if args.messages:
                            message_actions(uid, output, identifier, "shipping")
                    if args.outbox:
                        queue_reply(uid, output, identifier, fixture, "shipping", sample)
                        delta = compare(output / "shipping-queued.png", output / "peel-sample-queued.png")
                        (output / "outbox.json").write_text(json.dumps(delta, indent=2) + "\n")
                        print(delta, flush=True)
                    else:
                        subprocess.run(["xcrun", "simctl", "terminate", uid, identifier], check=False)
                    simctl("install", uid, str(reader))
                    upgrade = Path(tmp) / "upgrade.yaml"
                    upgrade.write_text(rollback.read_text() + '- assertVisible:\n    id: "disconnect"\n')
                    check(uid, upgrade, "", output)
                    simctl("io", uid, "screenshot", str(output / "upgrade.png"))
                    delta = compare(output / "rollback.png", output / "upgrade.png")
                    (output / "directory.json").write_text(json.dumps(delta, indent=2) + "\n")
                    print(delta, flush=True)
                    if args.console:
                        check(uid, IOS / "maestro/peel-console.yaml", "", output)
                        check(uid, IOS / "maestro/peel-revoke.yaml", "", output)
                        ready, _, _ = select.select([fixture.stdout], [], [], 5)
                        if not ready or fixture.stdout.readline().strip() != "Fixture pairing revoked":
                            raise RuntimeError("The synthetic computer did not confirm revocation")
                        print("Verified host revocation", flush=True)
                    if args.review:
                        check(uid, IOS / "maestro/peel-review.yaml", "", output)
                    if args.inbox:
                        inbox(uid, output, "peel")
                    if compare_thread:
                        # Only run this flow inside the fresh loopback pairing.
                        check(uid, reference_flow, "", output)
                        if args.outbox:
                            confirm_reply(uid, output, identifier, "peel", "up to date")
                            queue_reply(uid, output, identifier, fixture, "peel", "Fail")
                            simctl("install", uid, str(shipping))
                            check(uid, rollback, "", output)
                            check(uid, reference_flow, "", output)
                            confirm_reply(uid, output, identifier, "shipping", "Sign in to Cursor")
                            return
                        simctl("io", uid, "screenshot", str(output / "peel-thread.png"))
                        delta = compare(output / "shipping-thread.png", output / "peel-thread.png")
                        (output / "thread.json").write_text(json.dumps(delta, indent=2) + "\n")
                        print(delta, flush=True)
                        if args.tablet:
                            tablet_switch(uid, output, identifier, "peel")
                            delta = compare(output / "shipping-empty.png", output / "peel-empty.png")
                            (output / "empty.json").write_text(json.dumps(delta, indent=2) + "\n")
                            print(delta, flush=True)
                        if args.approval:
                            approval(uid, output, identifier, "peel")
                        if args.question:
                            question(uid, output, identifier, "peel",
                                     photo=args.question_photo, preview=args.question_preview)
                        if args.pages:
                            full_message(uid, output, identifier, "peel")
                        if args.messages:
                            message_actions(uid, output, identifier, "peel")
                    if args.actions:
                        actions = Path(tmp) / "actions.yaml"
                        source = (IOS / "maestro/inbox.yaml").read_text()
                        start = source.index('- tapOn: "Message Bruhs"')
                        actions.write_text(f"""appId: {identifier}
---
- tapOn: "Pin"
- assertVisible: "Unpin"
- tapOn: "Dictate"
- assertVisible: "Dictation is off in Simulator.*"
{source[start:]}- tapOn: "Thread options"
- tapOn: "Saved prompts"
- tapOn: "Save current draft"
- assertVisible: "Draft saved"
- tapOn: "Close panel"
- tapOn:
    id: "send"
- extendedWaitUntil:
    visible: "(?s).*up to date.*"
    timeout: 20000
- stopApp
- launchApp
- tapOn: ".*Check phone access.*"
- assertVisible: "Thread model, .*Sonnet.*"
- assertVisible: "Message Bruhs"
- tapOn: "Unpin"
- assertVisible: "Pin"
- assertVisible: "(?s).*up to date.*"
- tapOn: "Back"
- tapOn: "New thread"
- assertVisible: "Change project, bruhs-ai"
- tapOn: "Choose model.*"
- tapOn: "Use Sonnet 4.6, .*"
- assertVisible: "Choose model, Sonnet 4.6"
- tapOn: "Ask anything"
- inputText: "Fail"
- tapOn:
    id: "create-send"
- extendedWaitUntil:
    visible: "(?s).*Sign in to Cursor.*"
    timeout: 20000
- assertVisible: "Thread model, .*Sonnet.*"
- tapOn: "Thread options"
- tapOn: "Saved prompts"
- tapOn: "Insert Keep this draft"
- assertVisible: "Keep this draft"
""")
                        check(uid, actions, "", output)
                        simctl("io", uid, "screenshot", str(output / "conversation.png"))
                finally:
                    fixture.send_signal(signal.SIGTERM)
        finally:
            subprocess.run(["xcrun", "simctl", "shutdown", uid], check=False)
            simctl("delete", uid)


if __name__ == "__main__":
    main()
