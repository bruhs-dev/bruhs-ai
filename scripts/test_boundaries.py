import os
from pathlib import Path
import subprocess
import tempfile
import unittest

import architecture

ROOT = Path(__file__).resolve().parents[1]


class DependencyBoundaries(unittest.TestCase):
    def check_edge(self, name, dependency, **options):
        package = dict(name=name, id=name, manifest_path=f"crates/{name}/Cargo.toml",
                       dependencies=[dict(name=dependency, **options)])
        return list(architecture.violations(dict(packages=[package], workspace_members=[name])))

    def test_crates_without_doctests_reject_a_runnable_doc_example(self):
        with tempfile.TemporaryDirectory() as temp:
            lib = Path(temp) / "src" / "lib.rs"
            lib.parent.mkdir()
            lib.write_text("/// ```text\n/// shown, not run\n/// ```\n//! ```json\n//! {}\n//! ```\npub fn f() {}\n")
            package = dict(name="bruhs-x", id="x", targets=[dict(kind=["lib"], doctest=False, src_path=str(lib))])
            metadata = dict(packages=[package], workspace_members=["x"])
            self.assertEqual(list(architecture.doctest_violations(metadata)), [])
            lib.write_text(lib.read_text() + "/// ```no_run\n/// f();\n/// ```\npub fn g() {}\n")
            [error] = architecture.doctest_violations(metadata)
            self.assertIn("lib.rs:8: bruhs-x sets `doctest = false`", error)
            package["targets"][0]["doctest"] = True
            self.assertEqual(list(architecture.doctest_violations(metadata)), [])

    def test_peel_rejects_renamed_optional_build_and_test_edges(self):
        self.assertEqual(self.check_edge("peel-ui", "serde", kind="dev"), [])
        for dep, kind in [("gpui", "dev"), ("gpui_macos", "build"), ("bruhs-models", None)]:
            errors = self.check_edge("peel-ui", dep, rename="portable", optional=True, kind=kind)
            self.assertEqual(len(errors), 1)
            self.assertIn("crates/peel-ui/Cargo.toml", errors[0])
            self.assertIn("adapter", errors[0])

    def test_models_allow_portable_dependencies_and_keep_native_io_out(self):
        self.assertEqual(self.check_edge("bruhs-models", "bruhs-random", path="/random"), [])
        self.assertEqual(self.check_edge("bruhs-models", "tokio", kind="dev"), [])
        for dep in ["reqwest", "tokio", "rusqlite", "gpui", "ureq"]:
            errors = self.check_edge("bruhs-models", dep, rename="portable", target="cfg(unix)")
            self.assertEqual(len(errors), 1)
            self.assertIn("crates/bruhs-models/Cargo.toml", errors[0])
            self.assertIn("adapter", errors[0])

    def test_indirect_edges_report_chain_and_remedy(self):
        for root, forbidden in [("peel-ui", "bruhs-core"), ("peel-ui", "gpui_windows"),
                                ("bruhs-models", "tokio")]:
            tree = f"0{root} v1\n1parser v1\n2serde v1\n1bridge v1\n2{forbidden} v1 (*)\n"
            errors = list(architecture.tree_violations(root, "pkg/Cargo.toml", tree))
            self.assertEqual(len(errors), 1)
            self.assertIn(f"{root} -> bridge -> {forbidden}", errors[0])
            self.assertIn("pkg/Cargo.toml", errors[0])
            self.assertIn("adapter", errors[0])
            self.assertFalse(list(architecture.tree_violations(root, "pkg/Cargo.toml",
                                                                tree.replace(forbidden, "serde"))))


class PortableIo(unittest.TestCase):
    def test_models_lint_accepts_streams_and_rejects_aliased_native_io(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "Cargo.toml").write_text('[package]\nname="boundary"\nversion="0.1.0"\nedition="2021"\n')
            (root / "src").mkdir()
            models = ROOT / "crates/bruhs-models"
            (root / "clippy.toml").write_bytes((models / "clippy.toml").read_bytes())
            attributes = "".join(line for line in (models / "src/lib.rs").read_text().splitlines(True)
                                 if line.startswith("#![deny(clippy::disallowed_"))

            def lint(source):
                (root / "src/lib.rs").write_text(attributes + source)
                return subprocess.run(["cargo", "clippy", "--offline", "--lib"], cwd=root,
                                      env=dict(os.environ, CARGO_TARGET_DIR=str(root / "target")),
                                      capture_output=True, text=True)

            good = lint("pub fn save(out: &mut impl std::io::Write) -> std::io::Result<()> { out.write_all(b\"ok\") }")
            self.assertEqual(good.returncode, 0, good.stderr)
            for name in ["read_to_string", "write", "rename", "remove_file"]:
                bad = lint(f"use std::fs::{name} as native; pub fn save() {{ let _ = native::<&str"
                           + (", &str" if name in ["write", "rename"] else "") + ">; }")
                self.assertNotEqual(bad.returncode, 0, bad.stderr)
                self.assertIn("src/lib.rs", bad.stderr)
                self.assertIn("native adapter", bad.stderr)
