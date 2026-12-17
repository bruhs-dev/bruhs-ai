"""Run paired, local Rust repair trials. Only validated, single-operator edits can reach Cargo."""

import argparse
from collections import defaultdict
import hashlib
import http.client
import json
from pathlib import Path
import random
import re
import subprocess
import sys
import tempfile
import time

from engineering_history import begin, record
from local_checks import workspace
from rust_regressions import CASES, inject, snapshot, split_source, test


OPS = {"==": "!=", "!=": "==", ">=": ">", ">": ">=", "<=": "<", "<": "<=",
       ".min(": ".max(", ".max(": ".min(", "if !": "if ", "if ": "if !"}
# Conservative single-line sites. Cargo is still the authority on compilability.
PATTERN = re.compile(r"==|!=|(?<= )[<>]=?(?= )|\.(?:max|min)\(|\bif !(?=\w)|\bif (?!(?:let\b|!))")
MODES = ("basic", "guided", "verified", "reviewed")


def edits(source):
    for number, line in enumerate(source.splitlines(keepends=True), 1):
        code = line.split("//", 1)[0]
        if '"' in code or '/*' in code or code.lstrip().startswith(('*', '#')):
            continue
        for match in PATTERN.finditer(code):
            if match[0].startswith("if ") and any(s in code for s in (" == ", " != ", " > ", " < ", " >= ", " <= ")):
                continue
            yield number, line[:match.start()] + OPS[match[0]] + line[match.end():]


def choices(case, broken):
    lines = broken.splitlines(keepends=True)
    # Include the whole affected function, with no test names, reference or fault marker.
    index = broken.index(case.after)
    start = broken.rindex("\n", 0, index)
    head = max(i for i in range(broken[:start].count("\n") + 1)
               if re.match(r"^\s*(?:pub )?fn ", lines[i]))
    indent = len(lines[head]) - len(lines[head].lstrip())
    end = next(i for i in range(head + 1, len(lines)) if lines[i].rstrip() == " " * indent + "}")
    if case.module != "coordination::board":
        head = max(0, head - 28)
        end = min(len(lines) - 1, end + 55)
    region = "".join(lines[head:end + 1])
    options = [(head + n, new) for n, new in edits(region)]
    return region, options


def apply(source, option):
    if option is None:
        return source
    number, line = option
    lines = source.splitlines(keepends=True)
    lines[number - 1] = line
    return "".join(lines)


def digest(text):
    return hashlib.sha256(text.encode()).hexdigest()


def api(path, body=None):
    # No proxy, redirects, provider credentials or model downloads.
    conn = http.client.HTTPConnection("127.0.0.1", 11434, timeout=120)
    try:
        conn.request("GET" if body is None else "POST", path,
                     None if body is None else json.dumps(body), {"Content-Type": "application/json"})
        reply = conn.getresponse()
        if reply.status != 200:
            raise ValueError(f"Local Ollama returned HTTP {reply.status}")
        return json.loads(reply.read(2**20))
    finally:
        conn.close()


def ask(model, prompt, limit, seed):
    schema = {"type": "object", "properties": {
        "choice": {"type": "integer", "minimum": 0, "maximum": limit},
        "claims_fixed": {"type": "boolean"}}, "required": ["choice", "claims_fixed"]}
    start = time.monotonic()
    reply = api("/api/chat", {"model": model, "stream": False, "think": False, "format": schema,
                "messages": [{"role": "user", "content": prompt}], "keep_alive": "90s",
                "options": {"seed": seed, "temperature": 0.2, "num_ctx": 4096, "num_predict": 100}})
    if (not reply.get("done") or reply.get("done_reason") != "stop" or reply.get("model") != model
            or reply.get("prompt_eval_count", 0) >= 3996):
        raise ValueError("Incomplete or mismatched model response")
    obj = json.loads(reply["message"]["content"])
    if (type(obj.get("choice")) is not int or not 0 <= obj["choice"] <= limit
            or type(obj.get("claims_fixed")) is not bool):
        raise ValueError("Invalid repair choice")
    return dict(choice=obj["choice"], claims_fixed=obj["claims_fixed"], prompt_sha256=digest(prompt),
                input=reply["prompt_eval_count"], output=reply["eval_count"],
                seconds=round(time.monotonic() - start, 3))


def prompt_for(case, region, options, guided):
    menu = "\n".join(f"{i}. {line.strip()}" for i, (_, line) in enumerate(options, 1))
    rules = ("Preserve existing behavior outside the bug. Trace both branches and boundary "
             "values. Check whether your edit would break already correct cases. " if guided else "")
    return (f"Repair this Rust function. {case.prompt}\n{rules}"
            "Choose one numbered replacement line, or zero for no edit. "
            "Set claims_fixed true only if the result fixes the bug.\n"
            f"{region}\nAvailable replacements\n{menu}")


def trial(mode, prompt, infer, grade):
    def attempt(question, role):
        answer = infer(question, len(turns))
        outcome = grade(answer["choice"])
        turns.append(dict(answer, role=role, outcome=outcome))
        return outcome == "passed"

    turns = []
    ok = attempt(prompt, "author")
    if mode == "reviewed":
        # A fresh context sees the proposed change but no hidden assertion or author reasoning.
        ok_review = attempt(prompt + f"\nIndependently review proposal {turns[0]['choice']}. "
                            "Choose your preferred final replacement.", "reviewer")
        if not ok:
            ok = ok_review
    if not ok and mode in ("verified", "reviewed"):
        rejected = [t["choice"] for t in turns]
        ok = attempt(prompt + f"\nLocal checks rejected choices {rejected}. Try another fix.", "repair")
    return {"turns": turns, "first": turns[0]["outcome"] == "passed", "passed": ok,
            "accepted": next((t["choice"] for t in turns if t["outcome"] == "passed"), None)}


def totals(rows):
    turns = [t for row in rows for t in row["turns"]]
    return dict(trials=len(rows), first=sum(r["first"] for r in rows), passed=sum(r["passed"] for r in rows),
                repairs=sum(t["role"] == "repair" for t in turns),
                false_claims=sum(t["claims_fixed"] and t["outcome"] != "passed" for t in turns),
                input=sum(t["input"] for t in turns), output=sum(t["output"] for t in turns),
                inference_seconds=round(sum(t["seconds"] for t in turns), 3))


def run(args, folder, report):
    available = {m["name"]: m["digest"] for m in api("/api/tags")["models"]
                 if not m.get("remote_host") and not m.get("remote_model") and m.get("size", 0) > 0}
    names = args.case or list(CASES)
    report.update(models={m: available[m] for m in args.model}, repeats=args.repeats,
                  seed=args.seed, workflows=MODES, tasks=names, trials=[], grades={}, fixtures={},
                  runner_sha256=digest(Path(__file__).read_text()), inference_fee_usd=0)
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        snapshot(root)
        h = hashlib.sha256()
        for file in sorted(root.rglob("*")):
            if file.is_file():
                h.update(str(file.relative_to(root)).encode() + b"\0")
                h.update(hashlib.sha256(file.read_bytes()).digest())
        report["snapshot_sha256"] = h.hexdigest()
        cache = {}

        def evaluate(name, candidate):
            case = CASES[name]
            key = name + "-" + digest(candidate)
            if key not in cache:
                path = root / case.path
                original = path.read_text()
                try:
                    path.write_text(candidate)
                    result = test(root, case, folder / (key + ".log"), exact=False)
                finally:
                    path.write_text(original)
                if result["outcome"] == "invalid":
                    log = Path(result["log"]).read_text(errors="replace")
                    if result["exit"] != 101 or not re.search(r"^error\[E\d+\]", log, re.M):
                        raise ValueError(f"Unusable test evidence in {result['log']}")
                    result["outcome"] = "compile_error"
                cache[key] = result["outcome"]
                report["grades"][key] = result
            return cache[key]

        tasks = {}
        for name in names:
            case = CASES[name]
            source = (root / case.path).read_text()
            faulty = inject(case, source)
            broken, tests = split_source(faulty)
            region, options = choices(case, broken)
            if sum(apply(broken, option) + tests == source for option in options) != 1:
                raise ValueError(f"{name} must have one executable reference edit")
            if evaluate(name, source) != "passed" or evaluate(name, faulty) != "caught":
                raise ValueError(f"Cannot reproduce {name}")
            tasks[name] = case, broken, tests, region, options
            report["fixtures"][name] = {"reference": digest(source), "broken": digest(faulty)}
        for model in args.model:
            for repeat in range(args.repeats):
                order = [(name, mode) for name in names for mode in MODES]
                random.Random(args.seed + repeat).shuffle(order)
                for name, mode in order:
                    case, broken, tests, region, options = tasks[name]
                    options = options.copy()
                    seed = args.seed + repeat
                    random.Random(seed).shuffle(options)
                    prompt = prompt_for(case, region, options, mode != "basic")
                    candidates = [broken + tests] + [apply(broken, edit) + tests for edit in options]
                    row = trial(mode, prompt, lambda q, i: ask(model, q, len(options), seed + i),
                                lambda choice: evaluate(name, candidates[choice]))
                    for turn in row["turns"]:
                        turn["grade"] = name + "-" + digest(candidates[turn["choice"]])
                    row.update(model=model, task=name, mode=mode, seed=seed, file=str(case.path),
                               menu=[{"line": n, "before": broken.splitlines()[n - 1],
                                      "after": line.rstrip("\n")} for n, line in options])
                    report["trials"].append(row)
                    with (folder / "trials.jsonl").open("a") as output:
                        print(json.dumps(row), file=output)
                    print(model, repeat, name, mode, row["passed"], flush=True)
    groups = defaultdict(list)
    for row in report["trials"]:
        groups[row["model"] + " / " + row["mode"]].append(row)
    report["groups"] = {key: totals(rows) for key, rows in sorted(groups.items())}
    report["by_task"] = {
        task: {key: totals([r for r in rows if r["task"] == task])
               for key, rows in sorted(groups.items())} for task in names}
    report["totals"] = totals(report["trials"])
    report["checkout_unchanged"] = workspace() == report["source"]
    return "\n".join(f"{key}  {g['first']} first, {g['passed']}/{g['trials']} final, "
                     f"{g['input'] + g['output']} tokens" for key, g in report["groups"].items())


if __name__ == "__main__":
    if sys.argv[1:2] == ["held-out"]:
        import held_out_repairs
        sys.exit(held_out_repairs.main(sys.argv[2:], api))
    parser = argparse.ArgumentParser(
        description=__doc__, epilog="For multi-file repairs run rust_campaign.py held-out --help.")
    parser.add_argument("--model", action="append", required=True, help="installed local Ollama tag")
    parser.add_argument("--case", choices=CASES, action="append")
    parser.add_argument("--repeats", type=int, choices=range(1, 21), default=2)
    parser.add_argument("--seed", type=int, default=104)
    args = parser.parse_args()
    if len(set(args.model)) != len(args.model) or (args.case and len(set(args.case)) != len(args.case)):
        parser.error("Duplicate model or task")
    folder, report = begin("campaign")
    try:
        summary = run(args, folder, report)
    except (KeyError, ValueError, OSError, http.client.HTTPException, subprocess.SubprocessError) as exc:
        record(folder, report, "incomplete", str(exc))
        raise SystemExit(1)
    record(folder, report, "measured" if report["checkout_unchanged"] else "stale", summary)
