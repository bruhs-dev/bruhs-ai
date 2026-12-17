"""Grade versioned multi-file Bruhs repairs without exposing checks to the author."""

import argparse
from collections import Counter, defaultdict
import hashlib
import http.client
import json
import math
import os
from pathlib import Path
import shutil
import signal
import subprocess
import sys
import tempfile
import time

from engineering_history import begin, record
from local_checks import workspace

ROOT = Path(__file__).resolve().parents[1] / "bench/repairs"
SUITE = ROOT / "v1"
AUTHOR_SECONDS = 120
GRADE_SECONDS = 30


def digest(value):
    return hashlib.sha256(json.dumps(value, sort_keys=True, separators=(",", ":")).encode()).hexdigest()


def sources(root):
    return {file.name: file.read_text() for file in sorted(root.glob("*.rs"))}


def load_case(name):
    folder = SUITE / name
    definition = json.loads((folder / "case.json").read_text())
    start = sources(folder / "src")
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        for file, contents in start.items():
            (root / file).write_text(contents)
        subprocess.run(["git", "apply", "--no-index", str(folder / "reference.patch")],
                       cwd=root, check=True, timeout=10,
                       env=dict(PATH=os.environ["PATH"], GIT_CONFIG_NOSYSTEM="1", GIT_CONFIG_GLOBAL=os.devnull))
        fixed = sources(root)
    scope = definition["scope"]
    if len(set(scope)) < 2 or set(start) != set(fixed) or set(scope) != {f for f in start if start[f] != fixed[f]}:
        raise ValueError(f"{name}: reference must change exactly the declared multi-file scope")
    task = dict(id=f"v1/{name}", task=definition["task"], scope=scope, files=start, seconds=AUTHOR_SECONDS)
    task["start_sha256"] = digest(task)
    return dict(task=task, fix=definition["fix"], broken=definition["broken"], guards=definition["guards"],
                reference={file: fixed[file] for file in scope}, checks=(folder / "checks.rs").read_text())


def load_suite():
    pins = json.loads((SUITE / "manifest.json").read_text())
    cases = {name: load_case(name) for name in pins}
    if not cases or any(digest(case) != pins[name] for name, case in cases.items()):
        raise ValueError("Fixture drift. Review the tasks and version the suite before grading.")
    return cases


def compiler(root):
    toolchain = Path(subprocess.check_output(["rustc", "--print", "sysroot"], text=True).strip()).resolve()
    if sys.platform != "darwin" or not Path("/usr/bin/sandbox-exec").is_file():
        raise ValueError("Grading requires macOS Seatbelt for isolated Rust compilation")
    work = json.dumps(str(root))
    profile = f"""(version 1)
        (allow default)
        (deny network*)
        (deny file-read* (subpath "/Users") (subpath "/Volumes") (subpath "/private")
              (subpath "/opt") (subpath "/usr/local") (subpath {json.dumps(str(Path.home()))})
              (subpath {json.dumps(str(ROOT.parent.parent))}))
        (allow file-read* (subpath {json.dumps(str(toolchain))}) (subpath {work}))
        (deny file-write* (require-not (subpath {work})))"""
    return ["/usr/bin/sandbox-exec", "-p", profile, str(toolchain / "bin/rustc"),
            "--edition=2021", "--target=wasm32-unknown-unknown", "-C", "debuginfo=0"]


def execute(command, root, deadline, log):
    env = dict(PATH="/usr/bin:/bin", HOME=str(root), TMPDIR=str(root))
    with subprocess.Popen(command, cwd=root, env=env, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE,
                          stderr=log, start_new_session=True) as proc:
        try:
            out, _ = proc.communicate(timeout=max(0, deadline - time.monotonic()))
        except (subprocess.TimeoutExpired, KeyboardInterrupt):
            os.killpg(proc.pid, signal.SIGKILL)
            raise
        if proc.returncode:
            raise subprocess.CalledProcessError(proc.returncode, command)
        return out


def grade(case, files, log_path):
    task = case["task"]
    changed = sorted(name for name in files if files[name] != task["files"].get(name))
    unrelated = sorted(set(changed) - set(task["scope"]))
    result = dict(changed=changed, unrelated=unrelated, regressions=[], failed=[], passed=False)
    if unrelated:
        return dict(result, outcome="out_of_scope")
    with tempfile.TemporaryDirectory(prefix="bruhs-repair-") as tmp, log_path.open("xb") as log:
        root = Path(tmp).resolve()
        for file, contents in (task["files"] | files).items():
            (root / file).write_text(contents)
        rustc = compiler(root)
        deadline = time.monotonic() + GRADE_SECONDS
        stage = "compile"
        try:
            execute([*rustc, "--crate-type=rlib", "--crate-name=candidate", "lib.rs"], root, deadline, log)
            # The author library is frozen before any held-out source exists in the checkout.
            (root / "checks.rs").write_text(case["checks"])
            execute([*rustc, "--crate-type=cdylib", "--extern", "candidate=libcandidate.rlib", "checks.rs"],
                    root, deadline, log)
            stage = "execute"
            data = execute([shutil.which("node") or "node", "--wasm-max-mem-pages=512",
                            str(ROOT / "grade.mjs")], root, deadline, log)
        except subprocess.TimeoutExpired:
            return dict(result, outcome="timeout", stage=stage)
        except subprocess.CalledProcessError as exc:
            return dict(result, outcome="compile_error" if stage == "compile" else "invalid_module",
                        exit=exc.returncode)
    observed = json.loads(data)
    expected = case["broken"] + case["guards"]
    if (not case["broken"] or not case["guards"] or sorted(observed) != sorted(expected)
            or any(type(value) is not bool and value != "trap" for value in observed.values())):
        return dict(result, outcome="invalid_inventory")
    result["traps"] = [name for name in expected if observed[name] == "trap"]
    result["failed"] = [name for name in case["broken"] if observed[name] is not True]
    result["regressions"] = [name for name in case["guards"] if observed[name] is not True]
    result["passed"] = not result["failed"] and not result["regressions"]
    result["outcome"] = "passed" if result["passed"] else "trap" if result["traps"] else "failed"
    return result


def verify(name, case, folder):
    before = grade(case, {}, folder / f"{name}-before.log")
    after = grade(case, case["reference"], folder / f"{name}-after.log")
    evidence = dict(before=before, after=after, fix=case["fix"], sha256=digest(case))
    if (before["outcome"] != "failed" or before["failed"] != case["broken"]
            or before["regressions"] or not after["passed"]):
        raise ValueError(f"{name}: calibration failed {before} / {after}")
    return evidence


INSTRUCTIONS = (
    "Repair the Rust library. Reply once with a JSON object containing files "
    "(a map from changed filenames to complete replacement source strings) and "
    "claims_fixed (boolean). Edit only the listed scope. No tools, tests or retries."
)


def author_timeout(signum, frame):
    raise TimeoutError("Author time limit exceeded")


def infer(api, model, task):
    payload = {
        "model": model, "stream": False, "think": False, "format": "json",
        "messages": [{"role": "user", "content": INSTRUCTIONS + "\n" + json.dumps(task)}],
        "options": {"temperature": 0, "seed": 104, "num_ctx": 8192, "num_predict": 4096},
    }
    start = time.monotonic()
    previous = signal.signal(signal.SIGALRM, author_timeout)
    try:
        signal.setitimer(signal.ITIMER_REAL, AUTHOR_SECONDS)
        reply = api("/api/chat", payload)
    finally:
        signal.setitimer(signal.ITIMER_REAL, 0)
        signal.signal(signal.SIGALRM, previous)
    result = dict(start_sha256=task["start_sha256"], seconds=time.monotonic() - start,
                  input_tokens=reply.get("prompt_eval_count"), output_tokens=reply.get("eval_count"))
    if reply.get("model") != model or not reply.get("done") or reply.get("done_reason") != "stop":
        return dict(result, error="Incomplete or mismatched model response")
    try:
        answer = json.loads(reply["message"]["content"], object_pairs_hook=unique_object)
        result.update(files=answer["files"], claims_fixed=answer["claims_fixed"])
    except (KeyError, TypeError, ValueError):
        result["error"] = "Invalid model answer"
    return result


def trial(case, answer, log):
    row = dict(outcome="invalid", passed=False, false_claim=False, regressions=[], unrelated=[])
    if answer is None:
        return dict(row, outcome="missing")
    if not isinstance(answer, dict) or answer.get("start_sha256") != case["task"]["start_sha256"]:
        return dict(row, outcome="wrong_start")
    seconds = answer.get("seconds")
    tokens = [answer.get(key) for key in ("input_tokens", "output_tokens")]
    if type(seconds) not in (float, int) or not 0 <= seconds < math.inf:
        return row
    row.update(seconds=seconds)
    if any(type(n) is not int or n < 0 for n in tokens):
        return row
    row.update(input_tokens=tokens[0], output_tokens=tokens[1])
    if seconds > AUTHOR_SECONDS:
        return dict(row, outcome="timeout", stage="author")
    files = answer.get("files")
    claim = answer.get("claims_fixed")
    if (type(claim) is not bool or not isinstance(files, dict)
            or any(not isinstance(s, str) or len(s.encode()) > 65536 for s in files.values())):
        return row
    start = time.monotonic()
    row.update(grade(case, files, log))
    row.update(grade_seconds=round(time.monotonic() - start, 3), claims_fixed=claim,
               false_claim=claim and not row["passed"])
    return row


def totals(rows):
    measured = [row for row in rows if "input_tokens" in row]
    return dict(trials=len(rows), first=sum(row["passed"] for row in rows),
                outcomes=dict(Counter(row["outcome"] for row in rows)),
                regressions=sum(len(row["regressions"]) for row in rows),
                unrelated_files=sum(len(row["unrelated"]) for row in rows),
                false_claims=sum(row["false_claim"] for row in rows),
                usage_samples=len(measured), seconds=round(sum(row.get("seconds", 0) for row in rows), 3),
                input_tokens=sum(row["input_tokens"] for row in measured),
                output_tokens=sum(row["output_tokens"] for row in measured))


def unique_object(pairs):
    obj = dict(pairs)
    if len(obj) != len(pairs):
        raise ValueError("Duplicate JSON key. Supply one attempt per task.")
    return obj


def entrants(args, tasks, api):
    if args.model:
        if not args.approve_live:
            raise ValueError("Model calls require --approve-live")
        installed = {m["name"]: m["digest"] for m in api("/api/tags")["models"]
                     if not m.get("remote_host") and not m.get("remote_model") and m.get("size", 0) > 0}
        if len(set(args.model)) != len(args.model) or set(args.model) - installed.keys():
            raise ValueError("Choose distinct installed local models")
        return {name: {"model_digest": installed[name]} for name in args.model}
    result = {}
    for path in args.submission or []:
        data = json.loads(path.read_text(), object_pairs_hook=unique_object)
        if not isinstance(data, dict) or not isinstance(data.get("attempts"), dict):
            raise ValueError("Expected a submission with an attempts object")
        name = data.get("agent")
        if not isinstance(name, str) or not name.strip() or not name.isprintable() or name in result:
            raise ValueError("Supply distinct, nonempty agent names")
        if data["attempts"].keys() - tasks.keys():
            raise ValueError("Unknown task in submission")
        result[name] = {"attempts": data["attempts"]}
    return result


def campaign(args, api, folder, report):
    cases = load_suite()
    tasks = {case["task"]["id"]: case["task"] for case in cases.values()}
    report.update(version="v1", author_seconds=AUTHOR_SECONDS, grade_seconds=GRADE_SECONDS,
                  runner_sha256=digest([Path(__file__).read_text(), (ROOT / "grade.mjs").read_text()]),
                  fixtures={}, trials=[], mode="verify" if args.verify else "local" if args.model else "replay")
    for name, case in cases.items():
        report["fixtures"][name] = verify(name, case, folder)
    (folder / "tasks.json").write_text(json.dumps(dict(instructions=INSTRUCTIONS, tasks=tasks), indent=2))
    agents = entrants(args, tasks, api)
    if not agents:
        return f"{len(cases)} starting bugs reproduced and reference fixes verified"
    groups = defaultdict(list)
    for name, case in cases.items():
        task = case["task"]
        for agent, entry in agents.items():
            index = len(report["trials"])
            attempt = folder / f"attempt-{index}.json"
            answer = entry.get("attempts", {}).get(task["id"])
            start = time.monotonic()
            try:
                if args.model:
                    answer = infer(api, agent, task)
            except (KeyError, TypeError, ValueError, OSError, http.client.HTTPException) as exc:
                row = trial(case, None, None)
                row.update(outcome="timeout" if isinstance(exc, TimeoutError) else "author_error",
                           stage="author", seconds=time.monotonic() - start, error=type(exc).__name__)
            else:
                attempt.write_text(json.dumps(answer, indent=2))
                row = trial(case, answer, folder / f"attempt-{index}.log")
                row["submission"] = attempt.name
            row.update(agent=agent, task=task["id"], start_sha256=task["start_sha256"],
                       model_digest=entry.get("model_digest"))
            groups[agent].append(row)
            report["trials"].append(row)
            with (folder / "trials.jsonl").open("a") as output:
                print(json.dumps(row), file=output)
    report["groups"] = {agent: totals(rows) for agent, rows in groups.items()}
    return "\n".join(f"{agent} · {g['first']}/{g['trials']} first attempts correct · "
                     f"{g['regressions']} regressions · {g['unrelated_files']} unrelated files · "
                     f"{g['false_claims']} false claims · {g['seconds']}s · "
                     f"{g['input_tokens'] + g['output_tokens']} tokens ({g['usage_samples']} measured)"
                     for agent, g in report["groups"].items())


def main(argv, api):
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--verify", action="store_true", help="prove starting bugs and fixes, export tasks.json")
    mode.add_argument("--submission", type=Path, action="append", help="grade saved responses offline")
    mode.add_argument("--model", action="append", help="installed local Ollama tag")
    parser.add_argument("--approve-live", action="store_true", help="allow this live local model campaign")
    args = parser.parse_args(argv)
    if bool(args.model) != args.approve_live:
        parser.error("Only --model runs require and accept --approve-live")
    folder, report = begin("held-out")
    try:
        summary = campaign(args, api, folder, report)
        unchanged = workspace() == report["source"]
    except (KeyError, ValueError, OSError, http.client.HTTPException, subprocess.SubprocessError) as exc:
        record(folder, report, "incomplete", str(exc))
        return 1
    record(folder, report, "measured" if unchanged else "stale", summary)
    return int(not unchanged)
