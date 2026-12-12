"""Select one runnable binary from the JSON output of a successful Cargo build."""

import argparse
import json
import os
from pathlib import Path


def executable(messages, name, release=None, commit=None):
    binaries = []
    builds = {}
    for message in messages:
        reason = message["reason"]
        if reason == "build-script-executed":
            builds[message["package_id"]] = dict(message["env"])
        elif reason == "compiler-artifact":
            target = message["target"]
            if (target["name"] == name and "bin" in target["kind"]
                    and not message["profile"]["test"] and message.get("executable")):
                binaries.append(message)
    if len(binaries) != 1:
        raise ValueError(f"expected one {name} executable, found {len(binaries)}")
    artifact = binaries[0]
    if release is not None:
        env = builds.get(artifact["package_id"], {})
        if (not commit or env.get("BRUHS_BUILD_COMMIT") != commit
                or env.get("BRUHS_RELEASE_VERSION") != release):
            raise ValueError(f"{name} build metadata does not match {release} at {commit}")
    path = Path(artifact["executable"])
    if not path.is_file() or not os.access(path, os.X_OK):
        raise ValueError(f"{name} executable missing or not runnable at {path}")
    return path


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("log", type=Path)
    parser.add_argument("name")
    parser.add_argument("--release")
    parser.add_argument("--commit")
    args = parser.parse_args()
    with args.log.open(encoding="utf-8") as handle:
        print(executable(map(json.loads, handle), args.name, args.release, args.commit))


if __name__ == "__main__":
    main()
