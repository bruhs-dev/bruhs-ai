"""Live preview of the shared controls. Only synthetic gallery processes use this pipe."""

from contextlib import closing
from functools import cache
import json
from pathlib import Path
import queue
import re
import shutil
import subprocess
import sys
import tempfile
import threading
import time

import peel_dev
from peel_component import Component, compiler, module_commands

SOURCE = Path("crates/bruhs-ui/src/tokens.rs")
EXAMPLE = Path("crates/bruhs-ui/examples/gallery")
LAYOUT = EXAMPLE / "layout.rs"
LOGIC = EXAMPLE / "logic.rs"
COMPONENT = EXAMPLE / "component.rs"
WORKSPACE = Path("crates/bruhs-peel/src/workspace_components.rs")
NATIVE_FLAGS = ["-Cdebuginfo=0", "-Ccodegen-units=16"]
SIZES = (
    "EMPTY_STATE_GAP",
    "CHAT_COMPOSER_INPUT_INSET",
    "CHAT_COMPOSER_RADIUS",
    "CONTROL_HEIGHT",
    "APP_INPUT_TEXT_SIZE",
    "CHAT_HERO_SIZE",
)


def tokens(text):
    """Accept only literal changes. Anything outside these spans needs Cargo."""
    palette = re.search(r"^pub const BRUHS_LIGHT: Palette = Palette \{([^{}]*)\};", text, re.M)
    if not palette:
        return None
    spans = []
    for name, count in (("surface", 5), ("text", 6), ("accent", 6)):
        ramp = re.search(rf"\b{name}:\s*\[([^\]]+)\]", palette[1])
        if not ramp or not re.fullmatch(r"(?:\s*0x[0-9a-fA-F]{6}\s*,?\s*)+", ramp[1]):
            return None
        offset = palette.start(1) + ramp.start(1)
        matches = list(re.finditer(r"0x([0-9a-fA-F]{6})", ramp[1]))
        if len(matches) != count:
            return None
        spans.extend((offset + m.start(1), offset + m.end(1)) for m in matches)
    for name in SIZES:
        value = re.search(rf"^pub const {name}: u16 = ([0-9]+);", text, re.M)
        if not value:
            return None
        spans.append(value.span(1))
    payload = "style " + " ".join(text[a:b] for a, b in spans)
    for start, end in sorted(spans, reverse=True):
        text = text[:start] + "?" + text[end:]
    return text, payload


def layout(text):
    spans = []
    values = []
    for name, kind, pattern in [
        ("TITLE", "&str", r'"[^"\\\x00-\x1f]*"'),
        ("BUTTONS", "&str", r'"[^"\\\x00-\x1f]*"'),
        ("PADDING", "u16", "[0-9]+"),
        ("GAP", "u16", "[0-9]+"),
        ("CHOICES_FIRST", "bool", "false|true"),
        ("SHOW_KEYS", "bool", "false|true"),
    ]:
        field = re.search(rf"^pub const {name}: {kind} = ({pattern});$", text, re.M)
        if not field:
            return None
        spans.append(field.span(1))
        values.append(field[1].strip('"'))
    for a, b in sorted(spans, reverse=True):
        text = text[:a] + "?" + text[b:]
    return text, "layout " + "\t".join(values)


@cache
def wasm_runner():
    node = shutil.which("node")
    if not node:
        return None
    lib = subprocess.check_output(
        [compiler(), "--target=wasm32-unknown-unknown", "--print=target-libdir"], text=True
    ).strip()
    return node if Path(lib).is_dir() else None


def compile_logic(source):
    """Compile the same dependency-free Rust module used by a normal build."""
    with tempfile.TemporaryDirectory(prefix="peel-rules-") as tmp:
        build, run = module_commands(source, "rules", wasm_runner(), Path(tmp))
        subprocess.run(build, check=True, timeout=30)
        payload = subprocess.check_output(run, text=True, timeout=2).rstrip("\r\n")
        if not re.fullmatch(r"rules-v1(?: [0-9]{1,10}){9}", payload):
            raise ValueError("Invalid compiled gallery rules")
        return payload


def compile_component(source):
    return Component(source, wasm_runner())


def compile_workspace(source):
    """Build all variants together. No workspace data goes to the worker."""
    with closing(Component(source, wasm_runner(), workspace=True)) as worker:
        return worker.render("")


def patch(active, batch):
    paths = {Path(path).resolve() for _, path in batch}
    if len(paths) != 1 or not paths.issubset(active):
        return None
    path = paths.pop()
    parse, original = active[path]
    if parse in (compile_component, compile_workspace):
        try:
            return parse(path)
        except subprocess.CalledProcessError:
            # A valid edit may now import a workspace dependency unavailable to rustc alone.
            print("Component needs a full gallery build. Trying Cargo.", file=sys.stderr)
            return None
    if parse is compile_logic:
        return parse(path)
    new = parse(path.read_text(encoding="utf-8"))
    if original and new and original[0] == new[0]:
        return new[1]
    return None


class Preview:
    def __init__(self, binary, snapshot):
        self.child = subprocess.Popen(
            [binary, "--live"], stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True, encoding="utf-8"
        )
        self.lines = queue.Queue()
        self.writes = threading.Lock()
        self.workers = {}
        self.generation = 0
        self.reader = threading.Thread(target=self.read, daemon=True)
        self.reader.start()
        try:
            self.send(snapshot)
            restored = self.snapshot()
            if not snapshot.startswith("new") and not compatible(snapshot, restored):
                raise ValueError("Replacement gallery did not restore its state")
        except BaseException:
            self.close()
            raise

    def read(self):
        try:
            for line in self.child.stdout:
                line = line.rstrip("\r\n")
                if line.startswith("render "):
                    _, worker, revision, inputs = line.split(" ", 3)
                    component = self.workers.get(worker)
                    if component:
                        try:
                            view = component.render(inputs)
                        except ValueError as error:
                            print(error, file=sys.stderr)
                            view = "invalid"
                        self.send(f"frame {worker} {revision} {view}")
                else:
                    self.lines.put(line)
        except (OSError, ValueError) as error:
            if self.child.poll() is None:
                print(error, file=sys.stderr)
        finally:
            self.lines.put(None)

    def send(self, text):
        with self.writes:
            self.child.stdin.write(text + "\n")
            self.child.stdin.flush()

    def install(self, component):
        self.generation += 1
        worker = str(self.generation)
        self.workers[worker] = component
        try:
            reply = self.request(f"load {worker}")
        except BaseException:
            self.workers.pop(worker).close()
            raise
        # Retire the old generation only after the host validates its replacement.
        if reply == "styled":
            for old in list(self.workers):
                if old != worker:
                    self.workers.pop(old).close()
        else:
            self.workers.pop(worker).close()
        return reply

    def request(self, text):
        if isinstance(text, Component):
            return self.install(text)
        self.send(text)
        try:
            response = self.lines.get(timeout=10)
        except queue.Empty as error:
            raise ValueError("Gallery did not respond within ten seconds") from error
        if response is None:
            raise ValueError("Gallery closed before responding")
        return response

    def snapshot(self):
        response = self.request("snapshot")
        if response.startswith("blocked "):
            raise ValueError(response[8:])
        if not response.startswith(("snapshot v1 ", "snapshot app1 ")):
            raise ValueError("Unsupported gallery snapshot")
        return response.removeprefix("snapshot ")

    def close(self):
        if self.child.poll() is None:
            self.child.terminate()
            try:
                self.child.wait(timeout=3)
            except subprocess.TimeoutExpired:
                self.child.kill()
                self.child.wait()
        self.reader.join(timeout=3)
        for component in self.workers.values():
            component.close()
        self.workers.clear()
        self.child.stdin.close()
        self.child.stdout.close()


def compatible(saved, restored, *, check_focus=True):
    if saved.startswith("app1 "):
        if not restored.startswith("app1 "):
            return False
        before, after = json.loads(saved[5:]), json.loads(restored[5:])
        if not check_focus or before["focus"] is None:
            after["focus"] = before["focus"]
        return before == after
    before, after = saved.split(" "), restored.split(" ")
    if len(before) != 7 or len(after) != 7:
        return False
    if not check_focus or before[5] == "-":
        after[5] = before[5]
    return before == after


def rebuild(build, previous, folder, initial="new", *, timings=None):
    start = time.monotonic_ns()
    with peel_dev.build_environment() as (env, _):
        result = build(env, native=True)
        compiled = time.monotonic_ns()
        # A running .exe must not prevent Cargo from replacing its output.
        binary = folder / result.name
        shutil.copy2(result, binary)
    if previous and previous.child.poll() is not None:
        return None
    saved = previous.snapshot() if previous else initial
    candidate = Preview(binary, saved)
    if previous:
        try:
            # A keystroke can arrive while the replacement window is opening.
            if not compatible(saved, previous.snapshot(), check_focus=False):
                raise ValueError("Gallery changed during launch. Keeping the original window")
        except BaseException:
            candidate.close()
            raise
        previous.close()
    if timings is not None:
        timings.update(
            build_ms=(compiled - start) / 1e6,
            handoff_ms=(time.monotonic_ns() - compiled) / 1e6,
        )
    return candidate


def gallery(build, once, screen="controls"):
    app = screen != "controls"
    initial = f"new {screen}" if app else "new"
    if once:
        with tempfile.TemporaryDirectory() as folder:
            with peel_dev.build_environment() as (env, _):
                binary = shutil.copy2(build(env, native=True), folder)
            if not app:
                return subprocess.run([binary]).returncode
            preview = Preview(binary, initial)
            try:
                return preview.child.wait()
            finally:
                preview.close()
    from peel_watch import watch

    paths = peel_dev.inputs(peel_dev.options(["-p", "bruhs-peel" if app else "bruhs-ui"]))
    paths.append(EXAMPLE / "inspect.rs" if app else EXAMPLE)
    if not app:
        paths.append(Path("crates/bruhs-desktop/assets/fonts"))
    events = watch(paths, [WORKSPACE] if app else [SOURCE, LAYOUT, LOGIC, COMPONENT])
    next(events)
    current = None
    with tempfile.TemporaryDirectory(prefix="peel-gallery-") as temp:
        slots = [Path(temp) / str(n) for n in range(2)]
        for slot in slots:
            slot.mkdir()
        try:
            active = None
            dirty = True
            batch = set()
            while True:
                if current and current.child.poll() is not None:
                    return current.child.returncode
                if dirty or batch:
                    start = time.monotonic()
                    try:
                        update = patch(active, batch) if not dirty else None
                        if update:
                            name = (
                                "Component"
                                if isinstance(update, Component) or update.startswith("workspace-v1\t")
                                else {"layout": "Layout", "rules-v1": "Logic", "style": "Style"}[
                                    update.split()[0]
                                ]
                            )
                            if current.request(update) != "styled":
                                print(
                                    f"Invalid gallery {name.lower()}. Keeping the previous values.",
                                    file=sys.stderr,
                                )
                                continue
                            print(f"{name} accepted in {(time.monotonic()-start)*1000:.1f} ms", flush=True)
                        else:
                            dirty = True
                            inputs = {} if app else {SOURCE: tokens, LAYOUT: layout}
                            incoming = {
                                p.resolve(): (parse, parse(p.read_text(encoding="utf-8")))
                                for p, parse in inputs.items()
                            }
                            if app:
                                incoming[WORKSPACE.resolve()] = (compile_workspace, None)
                            else:
                                incoming[LOGIC.resolve()] = (compile_logic, None)
                                incoming[COMPONENT.resolve()] = (compile_component, None)
                            current = rebuild(build, current, slots[0], initial)
                            if not current:
                                return 0
                            slots.reverse()
                            active = incoming
                            print(f"Watching gallery ({screen}). Ctrl-C to stop.", flush=True)
                        dirty = False
                    except (OSError, ValueError, subprocess.SubprocessError) as error:
                        print(f"{error}. Waiting for another save.", file=sys.stderr)
                    finally:
                        batch = set()
                batch = next(events)
                while not batch and (not current or current.child.poll() is None):
                    batch = next(events)
        finally:
            events.close()
            if current:
                current.close()


def native_check(build, application):
    """Exercise the same two-process handoff on each desktop host."""
    with tempfile.TemporaryDirectory(prefix="peel-native-") as temp:
        folder = Path(temp)
        for compile_target, initial in [(build, "new"), (application, "new chat")]:
            with peel_dev.build_environment() as (env, _):
                binary = shutil.copy2(compile_target(env, native=True), folder)
            current = Preview(binary, initial)
            try:
                if initial == "new":
                    for payload in [
                        tokens(SOURCE.read_text(encoding="utf-8"))[1],
                        compile_logic(LOGIC),
                        "layout Preview\tButton styles\t18\t12\ttrue\tfalse",
                    ]:
                        if current.request(payload) != "styled":
                            raise ValueError("Native live edit failed")
                    if current.request(compile_component(COMPONENT)) != "styled":
                        raise ValueError("Native component replacement failed")
                    saved = "v1 true 280 1 3 draft " + "Review 🍊".encode().hex()
                else:
                    data = json.loads(current.snapshot()[5:])
                    data["drafts"] = {data["current"]: "Review 🍊"}
                    data["focus"] = "draft"
                    saved = "app1 " + json.dumps(data, ensure_ascii=False)
                other = Preview(binary, saved)
                try:
                    module = (
                        compile_component(COMPONENT) if initial == "new" else compile_workspace(WORKSPACE)
                    )
                    if other.request(module) != "styled":
                        raise ValueError("Component failed with a restored draft")
                    if not compatible(saved, other.snapshot()):
                        raise ValueError("Native snapshot round trip failed")
                finally:
                    other.close()
            finally:
                current.close()
            name = "controls" if initial == "new" else initial.removeprefix("new ")
            print(f"Native {name} handoff passed on {sys.platform}", flush=True)
