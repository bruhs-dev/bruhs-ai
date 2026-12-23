"""Test alternative Rust configurations separately, without workspace feature unification."""

import argparse
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile


def defaults(features):
    enabled = {"default"}
    pending = ["default"]
    while pending:
        for item in features.get(pending.pop(), []):
            if item in features and item not in enabled:
                enabled.add(item)
                pending.append(item)
    return enabled


def variants(metadata, packages):
    for package in metadata["packages"]:
        name = package["name"]
        if name not in packages or package["id"] not in metadata["workspace_members"]:
            continue
        features = package["features"]
        enabled = defaults(features)
        if name == "peel-ui" and "native" in enabled:
            yield "peel-ui-headless", name, []
        if name == "bruhs-ui" and "gpui" in enabled:
            yield "bruhs-ui-portable", name, []
        if name in {"bruhs-desktop", "bruhs-mobile", "bruhs-ui"} and "gpui" in features and "gpui" not in enabled:
            choose = ["--lib"] if name == "bruhs-ui" else ["--bin", name]
            yield name + "-gpui", name, [*choose, "--features", "gpui"]
        if name == "bruhs-mobile" and "peel-actions" in enabled:
            yield name + "-reader", name, ["--bin", name, "--features", "peel-reader"]
        for target in package["targets"]:
            required = target.get("required-features", [])
            if not target["test"] or set(required) <= enabled:
                continue
            kind = target["kind"][0]
            if kind not in ("bin", "test", "example"):
                continue
            binary = target["name"]
            choose = ["--" + kind, binary]
            yield binary, name, [*choose, "--features", ",".join(required)]
            if binary == "bruhs-mobile-peel" and "peel-actions" in features:
                yield binary + "-actions", name, [*choose, "--features", "peel-actions"]


def commands(metadata, packages, test_filter=None, offline=True):
    result = {}
    for label, package, flags in variants(metadata, packages):
        key = "test-" + label
        if key in result:
            raise ValueError(f"Duplicate feature test label {label} in {package}")
        result[key] = ["cargo", "test", *(["--offline"] if offline else []), "--locked",
                       "-p", package, "--no-default-features", *flags, "--no-fail-fast",
                       *(["--", test_filter] if test_filter else [])]
    return result


def main():
    from local_checks import passed_tests

    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--plan", action="store_true")
    parser.add_argument("--evidence", type=Path, help="retain separate variant logs for gate history")
    parser.add_argument("--ios", action="store_true", help="lint mobile variants on the iOS simulator target")
    args = parser.parse_args()
    metadata = json.loads(subprocess.check_output([
        "cargo", "metadata", "--locked", "--no-deps", "--format-version", "1"]))
    packages = {p["name"] for p in metadata["packages"]}
    if args.ios:
        plan = {label: ["cargo", "clippy", "--locked", "-p", name, "--no-default-features", *flags,
                        "--target", "aarch64-apple-ios-sim", "--", "-D", "warnings"]
                for label, name, flags in variants(metadata, {"bruhs-mobile"})}
    else:
        plan = commands(metadata, packages, offline=False)
    if args.plan:
        print(json.dumps(plan, indent=2))
        return 0
    env = dict(os.environ, CARGO_TERM_COLOR="never", BRUHS_SERVER_URL="http://127.0.0.1:0",
               BRUHS_CAPTURE_URL="http://127.0.0.1:0")
    if not plan:
        print("No matching non-default test configurations in this workspace.")
    with tempfile.TemporaryDirectory() as logs:
        results = []
        for index, (name, command) in enumerate(plan.items()):
            print(" ".join(command), flush=True)
            log = args.evidence / f"variant-{index}.log" if args.evidence else Path(logs) / "run.log"
            with log.open("wb") as output:
                code = subprocess.run(command, env=env, stdout=output, stderr=subprocess.STDOUT).returncode
            if args.evidence:
                results.append((command, code))
                (args.evidence / "variants.json").write_text(json.dumps(results) + "\n")
            print(log.read_text(errors="replace"), flush=True)
            if code or (not args.ios and not passed_tests(log)):
                sys.exit(f"{name} failed or ran no passing tests")
    return 0


if __name__ == "__main__":
    sys.exit(main())
