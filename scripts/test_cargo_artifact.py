import json
import os
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path

from cargo_artifact import executable
import gate_evidence


class PackagingTests(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name)
        self.build = self.root / "other target" / "arm64" / "release"
        self.build.mkdir(parents=True)
        self.messages = []
        for name in ["bruhs-server", "bruhs-desktop", "bruhs-mcp", "bruhs-capture"]:
            path = self.build / name
            path.write_text("#!/bin/sh\n# current\necho bruhs 1.2.3\n")
            path.chmod(0o755)
            self.messages.extend([
                dict(reason="build-script-executed", package_id=name,
                     env=[["BRUHS_BUILD_COMMIT", "abc"], ["BRUHS_RELEASE_VERSION", "1.2.3"]]),
                dict(reason="compiler-artifact", package_id=name, executable=str(path),
                     profile=dict(test=False), target=dict(name=name, kind=["bin"])),
            ])

    def test_missing_ambiguous_or_wrong_metadata_fails(self):
        for messages in [[], self.messages * 2, self.messages[1:]]:
            with self.assertRaises(ValueError):
                executable(messages, "bruhs-server", "1.2.3", "abc")
        for version, commit in [("1.2.4", "abc"), ("1.2.3", "old")]:
            with self.assertRaises(ValueError):
                executable(self.messages, "bruhs-server", version, commit)
        self.messages[1]["target"]["kind"] = ["example"]
        with self.assertRaises(ValueError):
            executable(self.messages, "bruhs-server")
        (self.build / "bruhs-capture").unlink()
        with self.assertRaises(ValueError):
            executable(self.messages, "bruhs-capture")

    def test_bundle_stages_only_the_reported_artifacts(self):
        # Run the real shell assembly in a disposable checkout. Stub every
        # platform, build and packaging operation including the signing step.
        source = Path(__file__).resolve().parent
        scripts = self.root / "scripts"
        scripts.mkdir()
        for name in ["bundle-macos.sh", "cargo_artifact.py"]:
            shutil.copy(source / name, scripts)
        packaging = self.root / "packaging/macos"
        packaging.mkdir(parents=True)
        for name in ["AppIcon.icns", "Info.plist.in"]:
            (packaging / name).touch()
        (self.root / "artifacts").write_text("".join(json.dumps(m) + "\n" for m in self.messages))
        (self.build / "libfixture.dylib").write_text("current")
        stale = self.root / "target/release"
        stale.mkdir(parents=True)
        for binary in self.build.iterdir():
            (stale / binary.name).write_text("stale")
        commands = {
            "uname": 'if [ "$1" = -m ]; then echo arm64; else echo Darwin; fi',
            "git": "echo abc", "cargo": "cat artifacts", "cargo-about": "exit 1",
            "plutil": ":", "third-party-licenses.sh": ":", "install_name_tool": ":",
            "otool": 'grep -q current "$2" || exit 1; echo " @rpath/libfixture.dylib (version)"',
            "lipo": 'test "$2" = -verify_arch && test "$3" = arm64 && test "${1##*/}" != "$WRONG_ARCH"',
            "codesign": "exit 42",
        }
        for name, command in commands.items():
            path = scripts / name
            path.write_text("#!/bin/sh\n" + command + "\n")
            path.chmod(0o755)
        env = dict(os.environ, BRUHS_RELEASE_COMMIT="abc", PATH=str(scripts) + os.pathsep + os.environ["PATH"])
        run = subprocess.run(["bash", scripts / "bundle-macos.sh", "1.2.3"], env=env,
                             cwd=self.root, capture_output=True, text=True)
        self.assertEqual(run.returncode, 42, run.stderr)
        contents = self.root / "dist/Bruhs.app/Contents"
        for binary in self.build.iterdir():
            folder = "Frameworks" if binary.suffix == ".dylib" else "MacOS"
            self.assertEqual((contents / folder / binary.name).read_bytes(), binary.read_bytes())

            wrong = subprocess.run(["bash", scripts / "bundle-macos.sh", "1.2.3"],
                                   env=dict(env, WRONG_ARCH=binary.name),
                                   cwd=self.root, capture_output=True, text=True)
            self.assertEqual(wrong.returncode, 1, wrong.stderr)
            self.assertIn("Missing arm64 slice", wrong.stderr)
            self.assertIn(binary.name, wrong.stderr)

    def test_release_pins_checkout_across_native_workflow_wait(self):
        scripts = self.root / "scripts"
        scripts.mkdir()
        for name in ["release.sh", "gate_evidence.py", "local_checks.py", "engineering_history.py",
                     "engineering_flakes.py"]:
            shutil.copy(Path(__file__).with_name(name), scripts)
        (self.root / "CHANGELOG.md").write_text("## [1.2.3] - 2026-01-01\n\nFixture.\n")
        # Stand-ins record publishing calls but never contact a remote or sign.
        commands = {
            "rustc": "echo pinned", "cargo": "echo pinned", "npm": "echo pinned",
            "node": ":", "makensis": ":", "rsvg-convert": ":", "dpkg-deb": ":",
            "git": """
case "$1" in
  status) exit 0 ;;
  rev-parse) [ "$2" != "-q" ] || exit 1; cat head ;;
  ls-remote) exit 2 ;;
  fetch) exit 0 ;;
  *) exit 2 ;;
esac""",
            "gh": """
if [ "$1" = run ] && [ "$MOVE" = yes ]; then echo moved >head; fi
if [ "$1" = run ] && [ "$MOVE" = replace ]; then
  (cd dist && echo replacement >Bruhs-macOS-arm64.dmg && echo replacement >Bruhs-macOS-arm64.zip &&
   shasum -a 256 Bruhs-macOS-* >SHA256SUMS) || exit 1
fi
if [ "$1" = release ]; then echo "$*" >>published; fi
exit 0""",
            "uname": "echo arm64",
            "bundle-macos.sh": """
test "$BRUHS_RELEASE_COMMIT" = abc && mkdir -p dist && cd dist &&
echo signed >Bruhs-macOS-arm64.dmg && echo signed >Bruhs-macOS-arm64.zip &&
shasum -a 256 Bruhs-macOS-* >SHA256SUMS""",
            "package-native.sh": 'test "$BRUHS_RELEASE_COMMIT" = abc',
        }
        for name, command in commands.items():
            path = scripts / name
            path.write_text("#!/bin/sh\n" + command + "\n")
            path.chmod(0o755)
        env = dict(os.environ, PATH=str(scripts) + os.pathsep + os.environ["PATH"])
        (self.root / "head").write_text("abc\n")
        missing = subprocess.run(["bash", scripts / "release.sh", "1.2.3", "111"],
                                 env=env, cwd=self.root, capture_output=True, text=True)
        self.assertNotEqual(missing.returncode, 0)
        self.assertIn("Gate evidence unavailable", missing.stderr)
        self.assertFalse((self.root / "dist").exists())
        directory = Path("target/gate/run.fixture")
        evidence = self.root / directory
        evidence.mkdir(parents=True)
        command = ["python3", "scripts/gate_evidence.py"]
        subprocess.run([*command, "begin", directory, "full"], cwd=self.root, env=env, check=True)
        (evidence / "steps").write_text("".join(
            f"{step} 0 1\n" for step in gate_evidence.COMMON + gate_evidence.EXTRA))
        (evidence / "test.log").write_text("test result: ok. 1 passed; 0 failed; 0 ignored\n")
        (evidence / "mobile-targets.log").touch()
        subprocess.run([*command, "finish", directory], cwd=self.root, env=env, check=True)
        for move in ["yes", "replace", "no"]:
            (self.root / "head").write_text("abc\n")
            env = dict(os.environ, MOVE=move, PATH=str(scripts) + os.pathsep + os.environ["PATH"])
            run = subprocess.run(["bash", scripts / "release.sh", "1.2.3", "111"],
                                 env=env, cwd=self.root, capture_output=True, text=True)
            if move != "no":
                self.assertNotEqual(run.returncode, 0)
                expected = "clean commit" if move == "yes" else "assets changed"
                self.assertIn(expected, run.stderr)
                self.assertFalse((self.root / "published").exists())
            else:
                self.assertEqual(run.returncode, 0, run.stderr)
                self.assertIn("--target abc ", (self.root / "published").read_text())
