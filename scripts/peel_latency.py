"""Observe a synthetic gallery change in a native window after a real file save."""

from contextlib import contextmanager, ExitStack
from functools import partial
import json
import math
from pathlib import Path
import re
import select
import shutil
import subprocess
import sys
import tempfile
import time

import peel_gallery as live

TARGETS = {"style": 16, "view": 100, "logic": 500, "component": 500, "restart": 500}
OUTPUT = Path("target/peel-dev/latency.json")


def window_link(folder):
    link = ["--", *live.NATIVE_FLAGS]
    if sys.platform == "darwin":
        window = folder / "window.o"
        subprocess.run(
            ["clang", "-fobjc-arc", "-fblocks", "-c", "scripts/peel_window.m", "-o", window], check=True
        )
        link.extend(["-C", f"link-arg={window}"])

    return link


def setup_workspace(folder):
    from peel_cli import application

    source = folder / live.WORKSPACE.name
    (folder / "preview").mkdir()
    for name in (source.name, "workspace_parts.rs", "preview/compile_workspace.rs"):
        shutil.copyfile(live.WORKSPACE.parent / name, folder / name)
    return partial(application, link=window_link(folder)), {"component": source}


def setup(folder):
    """Use private source files. Never modify a developer's checkout to time a rebuild."""
    example = folder / live.EXAMPLE
    shutil.copytree(live.EXAMPLE, example)
    fonts = Path("crates/bruhs-desktop/assets/fonts")
    (folder / fonts).mkdir(parents=True)
    for name in ["MonaspaceArgon-Regular.otf", "MonaspaceArgon-SemiBold.otf"]:
        shutil.copyfile(fonts / name, folder / fonts / name)
    manifest = folder / "Cargo.toml"
    manifest.write_text(
        f"""[package]
name = "peel-latency"
version = "0.0.0"
edition = "2021"
[workspace]
[[bin]]
name = "peel-latency"
path = "{live.EXAMPLE.as_posix()}/main.rs"
[dependencies]
bruhs-ui = {{ path = {json.dumps(Path("crates/bruhs-ui").resolve().as_posix())} }}
peel = {{ package = "peel-ui", path = {json.dumps(Path("crates/peel").resolve().as_posix())}, features = ["native"] }}
[features]
gallery-capture = ["peel/fontations"]
[profile.dev]
debug = "line-tables-only"
[profile.dev.package.peel-ui]
codegen-units = 64
""",
        encoding="utf-8",
    )
    shutil.copyfile("Cargo.lock", folder / "Cargo.lock")
    main = example / "main.rs"
    original = main.read_text(encoding="utf-8")
    marker = """let green = self.style.palette.surface[0] == 0x00ff00
            || self.design.padding == 37 || self.rule().next(0) == 2 || self.parts().status_first;
        let band = spacer().height(32).background(Rgb::from_hex(if green {0x00ff00} else {0xff0000}));
        column([self.body(), band]).gap(0)"""
    instrumented = original.replace('run("Peel gallery",', 'run("Peel latency",').replace(
        "            self.body()\n        }", f"            {marker}\n        }}", 1
    )
    if marker not in instrumented or 'run("Peel latency",' not in instrumented:
        raise ValueError("The gallery changed. Check the timing fixture.")
    main.write_text(instrumented, encoding="utf-8")
    logic = example / "logic.rs"
    logic.write_text(edit("logic", "", False), encoding="utf-8")
    component = example / "component.rs"
    component.write_text(edit("component", component.read_text(encoding="utf-8"), False), encoding="utf-8")
    style = folder / "tokens.rs"
    shutil.copyfile(live.SOURCE, style)
    layout = example / "layout.rs"
    layout.write_text(edit("view", layout.read_text(encoding="utf-8"), False), encoding="utf-8")
    subprocess.run(
        ["cargo", "metadata", "--format-version=1", "--offline", "--manifest-path", manifest],
        stdout=subprocess.DEVNULL,
        check=True,
    )

    link = window_link(folder)

    def build(env, *, native):
        rows = subprocess.check_output(
            [
                "cargo",
                "rustc",
                "--offline",
                "--locked",
                "--manifest-path",
                manifest,
                "--message-format=json-render-diagnostics",
                *link,
            ],
            env=env,
            text=True,
        )
        (binary,) = [row["executable"] for row in map(json.loads, rows.splitlines()) if row.get("executable")]
        return Path(binary)

    return build, {"style": style, "view": layout, "logic": logic, "component": component}


def edit(kind, text, green):
    if kind in ("logic", "restart"):
        step = 2 if green else 1
        return f"""use super::rules::Rule;

pub fn counter(stage: usize) -> Rule {{
    let step = if stage == 0 {{ {step} }} else {{ 1 }};
    Rule {{ step, reset: 0, limit: u32::MAX }}
}}
"""
    if kind == "workspace":
        value = "!compact" if green else "false"
        source, matches = re.subn(r"(?m)^( +settings_first: )[^,]+,", rf"\g<1>{value},", text)
        if matches != 1:
            raise ValueError("The dock changed. Check the timing fixture.")
        return source
    if kind == "component":
        # Recompile a state-dependent branch that moves the status above the buttons.
        value = "stage == 0 && count < rule.limit" if green else "false"
        source, matches = re.subn(r"(?m)^( +status_first: )[^,]+,", rf"\g<1>{value},", text)
        if matches != 1:
            raise ValueError("The component changed. Check the timing fixture.")
        return source
    if kind == "view":
        return re.sub(r"(?<=pub const PADDING: u16 = )[0-9]+;", "37;" if green else "28;", text)
    return re.sub(
        r"(pub const BRUHS_LIGHT: Palette = Palette \{\s*surface: \[)0x[0-9a-fA-F]{6}",
        r"\g<1>" + ("0x00ff00" if green else "0xff0000"),
        text,
    )


@contextmanager
def sampler(folder):
    if sys.platform != "darwin":
        from peel_pixels import observe

        with ExitStack() as stack:
            yield lambda pid: stack.enter_context(observe(pid))
        return
    child = subprocess.Popen([folder / "frame"], stdin=subprocess.PIPE, stdout=subprocess.PIPE)
    try:

        def attach(pid):
            child.stdin.write(f"{pid}\n".encode())
            child.stdin.close()
            return wait

        def wait(color):
            if not select.select([child.stdout], [], [], 10)[0]:
                raise ValueError("No frame observed within ten seconds. Keep the timing window visible.")
            line = child.stdout.readline().decode().split()
            if len(line) != 4 or line[0] != color:
                raise ValueError(f"Missing {color} gallery frame")
            return int(line[1]), line[2], int(line[3])

        yield attach
    finally:
        if child.poll() is None:
            child.terminate()
            child.wait(timeout=5)
        child.stdin.close()
        child.stdout.close()


def summary(rows):
    result = {}
    for kind, target in TARGETS.items():
        values = sorted(r["ms"] for r in rows if r["kind"] == kind and not r["warmup"])
        if values:
            stats = {f"p{p}": values[math.ceil(len(values) * p / 100) - 1] for p in (50, 95, 99)}
            offscreen = any(r.get("window") == "offscreen" for r in rows if r["kind"] == kind)
            result[kind] = dict(
                stats,
                target=target,
                count=len(values),
                offscreen=offscreen,
                passed=not offscreen and stats["p95"] < target,
            )
    return result


def run(args):
    from peel_watch import watch

    screen = getattr(args, "screen", "controls")
    workspace = screen != "controls"
    if workspace and args.kind not in ("all", "component"):
        raise ValueError("App screens support --kind component")
    if not 1 <= args.samples <= 100:
        raise ValueError("Choose 1 to 100 samples")
    rows = []
    with tempfile.TemporaryDirectory(prefix="peel-timing-") as tmp:
        folder = Path(tmp)
        if sys.platform == "darwin":
            subprocess.run(
                ["swiftc", "-parse-as-library", "-O", "scripts/peel_frame.swift", "-o", folder / "frame"],
                check=True,
            )
        build, files = setup_workspace(folder) if workspace else setup(folder)
        slots = [folder / "a", folder / "b"]
        for slot in slots:
            slot.mkdir()
        current = live.rebuild(build, None, slots[0], f"new timing {screen}" if workspace else "new")
        slots.reverse()
        try:
            with ExitStack() as handles:
                attach = handles.enter_context(sampler(folder))
                frame = attach(current.child.pid)
                _, visibility, refresh = frame("red")
                if args.enforce and sys.platform == "darwin" and (visibility != "onscreen" or not refresh):
                    raise ValueError(
                        "Timing window is offscreen. Run on a visible desktop with a known display."
                    )
                if args.kind == "restart":
                    handles.close()
                    files = {"restart": files["logic"]}
                for kind, source in files.items():
                    if args.kind not in (kind, "all"):
                        continue
                    parse = {"style": live.tokens, "view": live.layout}.get(kind)
                    active = {}
                    if parse:
                        active[source.resolve()] = (parse, parse(source.read_text(encoding="utf-8")))
                    elif kind == "logic":
                        active[source.resolve()] = (live.compile_logic, None)
                    elif kind == "component":
                        active[source.resolve()] = (
                            live.compile_workspace if workspace else live.compile_component,
                            None,
                        )
                    events = watch([source], [source], timeout=1)
                    handles.callback(events.close)
                    next(events)
                    for i in range(args.samples + 2):
                        green = i % 2 == 0
                        text = edit(
                            "workspace" if workspace else kind, source.read_text(encoding="utf-8"), green
                        )
                        with source.open("w", encoding="utf-8") as output:
                            output.write(text)
                            output.flush()
                            start = time.monotonic_ns()
                        batch = next(events)
                        if not batch:
                            raise ValueError("File watcher missed the timing edit")
                        detected = time.monotonic_ns()
                        message = live.patch(active, batch)
                        prepared = time.monotonic_ns()
                        color = "green" if green else "red"
                        phases = {}
                        accepted = None
                        if kind == "restart":
                            with sampler(folder) as attach:
                                current = live.rebuild(build, current, slots[0], timings=phases)
                                if not current:
                                    raise ValueError("Timing window closed during rebuild")
                                slots.reverse()
                                end, state, hz = attach(current.child.pid)(color)
                        else:
                            if not message or current.request(message) != "styled":
                                raise ValueError("Live update rejected")
                            accepted = time.monotonic_ns()
                            end, state, hz = frame(color)
                        if not start <= detected <= prepared <= end <= time.monotonic_ns():
                            raise ValueError("Invalid clock or stale frame")
                        rows.append(
                            dict(
                                **phases,
                                host_pid=current.child.pid,
                                kind=kind,
                                warmup=i < 2,
                                ms=(end - start) / 1e6,
                                window=state,
                                max_hz=hz,
                                ack_ms=(accepted - start) / 1e6 if accepted else None,
                                prepare_ms=(prepared - detected) / 1e6,
                                watch_ms=(detected - start) / 1e6,
                            )
                        )
                        print(f"{kind} {'warmup' if i<2 else i-1}   {rows[-1]['ms']:.2f} ms", flush=True)
                    events.close()
                    if green and args.kind == "all" and kind != "component":
                        if parse:
                            reset = parse(edit(kind, text, False))[1]
                        else:
                            source.write_text(edit(kind, text, False), encoding="utf-8")
                            reset = live.compile_logic(source)
                        if current.request(reset) != "styled":
                            raise ValueError("Could not reset the timing marker")
                        frame("red")
        finally:
            current.close()
    stats = summary(rows)
    OUTPUT.parent.mkdir(parents=True, exist_ok=True)
    method = "window displayTime" if sys.platform == "darwin" else "window pixel observation"
    report = dict(host=sys.platform, screen=screen, boundary=method, samples=rows, summary=stats)
    if "logic" in stats or "component" in stats:
        report["compiler"] = "rustc-wasm" if live.wasm_runner() else "rustc-native"
    OUTPUT.write_text(json.dumps(report, indent=2), encoding="utf-8")
    for kind, data in stats.items():
        verdict = "offscreen" if data["offscreen"] else "pass" if data["passed"] else "over"
        print(f"{kind} p95 {data['p95']:.2f} ms   target < {data['target']} ms   " f"{verdict}")
    print(f"Raw samples in {OUTPUT}")
    hidden = any(r["window"] == "offscreen" for r in rows)
    if hidden:
        print("Offscreen samples detected. These are compositor timings only. Visible budgets cannot pass.")
    return int(args.enforce and (hidden or any(not v["passed"] for v in stats.values())))
