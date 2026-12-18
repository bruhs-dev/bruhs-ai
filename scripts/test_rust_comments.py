import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

LINT = Path(__file__).with_name("rust_comments.py").resolve()


class RustComments(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.env = dict(os.environ, GIT_CONFIG_NOSYSTEM="1", GIT_CONFIG_GLOBAL=os.devnull)
        self.git("init", "-q")
        self.write("src/lib.rs", "// legacy\nfn old() {} // old label\n/* existing\n   block */\n")
        self.commit("before")
        self.base = self.git("rev-parse", "HEAD").strip()

    def git(self, *args):
        return subprocess.check_output(["git", "-c", "user.name=fixture", "-c",
            "user.email=test@example.test", "-c", "commit.gpgsign=false", *args],
            cwd=self.root, env=self.env, text=True)

    def commit(self, subject):
        self.git("add", ".")
        self.git("commit", "-qm", subject)

    def write(self, name, source):
        path = self.root / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(source)
        return path

    def lint(self, *args, status=1):
        run = subprocess.run([sys.executable, str(LINT), *args], cwd=self.root,
                             env=self.env, capture_output=True, text=True)
        self.assertEqual(run.returncode, status, run.stderr + run.stdout)
        return run.stderr

    def test_respects_shared_cargo_cache(self):
        from unittest import mock
        with mock.patch.object(sys, "path", [str(LINT.parent), *sys.path]):
            import rust_comments
        shared = str(self.root / "shared cache")
        with mock.patch.dict(os.environ, CARGO_TARGET_DIR=shared), mock.patch.object(subprocess, "run") as cargo:
            cargo.return_value.stdout = b"[]"
            list(rust_comments.parse([(self.root / "file.rs", None, "fn main() {}")]))
            command = cargo.call_args.args[0]
            if "--target-dir" in command:
                self.assertEqual(command[command.index("--target-dir") + 1], shared)

    def test_additions_in_dirty_and_clean_trees(self):
        self.write("src/lib.rs", "// legacy\nfn renamed() {} // old label\n/* existing\n   added\n   block */\n")
        self.write("tests/with space.rs", "// TODO remove\nfn test() {} // label\n")
        self.git("add", "tests")
        self.write("bench/new.rs", "// fn commented_out() {}\n// WHY: old\n")
        self.write("third_party/lib.rs", "// vendor\n")
        self.write("tools/new.rs", "/* one */ /* two */\n")
        self.write("target/out.rs", "// generated\n")
        for state in ["dirty", "committed"]:
            if state == "committed":
                self.commit("after")
            errors = self.lint("--base", self.base)
            for at in ["src/lib.rs:4:", "tests/with space.rs:1:", "tests/with space.rs:2:",
                       "bench/new.rs:1:", "bench/new.rs:2:", "tools/new.rs:1:"]:
                self.assertIn(at, errors)
            self.assertEqual(errors.count("tools/new.rs:1:"), 2)
            self.assertNotIn("src/lib.rs:2:", errors)
            self.assertNotIn("third_party/", errors)
            self.assertNotIn("target/", errors)
            self.assertIn("test", errors.lower())
        self.assertIn("bench/new.rs:1:", self.lint())
        self.lint("--base", "HEAD", status=0)
        self.lint("--base", "missing-revision", status=2)

    def test_moved_files_keep_their_comments_and_report_only_new_ones(self):
        self.git("mv", "src/lib.rs", "src/moved.rs")
        self.lint("--base", self.base, status=0)
        path = self.root / "src/moved.rs"
        path.write_text(path.read_text() + "fn later() {} // new label\n")
        self.git("add", "src")
        errors = self.lint("--base", self.base)
        self.assertIn("src/moved.rs:5:", errors)
        self.assertNotIn("src/moved.rs:1:", errors)

    def test_comments_moved_to_a_new_file_stay_old_but_copies_are_new(self):
        self.write("src/lib.rs", "fn old() {}\n")
        self.write("src/moved.rs", "// legacy\nfn moved() {} // old label\n/* existing\n   block */\n")
        self.lint("--base", self.base, status=0)
        self.write("src/copy.rs", "// legacy\n")
        errors = self.lint("--base", self.base).splitlines()
        self.assertEqual(len(errors), 1)
        self.assertRegex(errors[0], r"^src/(copy|moved)\.rs:1: ")

    def test_default_includes_commits_since_adoption_and_scopes_to_packages(self):
        self.write("scripts/rust_comments.py", "")
        self.commit("adopt lint")
        self.write("other/lib.rs", "// committed\n")
        self.commit("new comment")
        self.write("README.md", "No Rust changes here.")
        self.commit("docs")
        self.assertIn("other/lib.rs:1:", self.lint())
        self.lint("--scope", "src", status=0)

    def test_wrapped_assignments_attributes_and_multiline_reasons(self):
        self.write("src/lib.rs", """fn read(p: *const u8) {
    // SAFETY: The caller provided an initialized pointer.
    let value =
        unsafe { p.read() };
    // SAFETY: The pointer remains valid inside the call.
    let _ =
        Some(unsafe { p.read() });
    // SAFETY:
    // The allocation is still live.
    unsafe { p.read() };
}
// SAFETY: This symbol name is unique.
#[unsafe(no_mangle)]
pub fn export() {}
""")
        self.lint("--base", self.base, status=0)

    def test_module_docs_follow_external_module_visibility(self):
        self.write("src/lib.rs", "pub mod api;\nmod internal;\n")
        self.write("src/api.rs", "//! External API.\npub mod nested;\n")
        self.write("src/api/nested/mod.rs", "/*! Nested public module. */\n")
        self.write("src/internal.rs", "//! Private details.\n")
        errors = self.lint("--base", self.base)
        self.assertIn("src/internal.rs:1:", errors)
        self.assertNotIn("src/api", errors)

    def test_private_type_does_not_expose_its_methods(self):
        self.write("src/lib.rs", """struct Internal;
impl Internal {
    /// Local detail.
    pub fn local() {}
}
""")
        self.assertIn("src/lib.rs:3:", self.lint("--base", self.base))

    def test_macro_rules_allows_docs_on_public_items_only(self):
        self.write("src/lib.rs", """macro_rules! catalog {
    ($($name:ident),*) => {
        /// Shared icons.
        #[derive(Clone)]
        pub enum Icon { $($name),* }
        /// Local details.
        pub(crate) fn internal() {}
        /// Private.
        fn private() {}
        // TODO change this
    };
}
""")
        errors = self.lint("--base", self.base)
        self.assertNotIn("src/lib.rs:3:", errors)
        for line in (6, 8, 10):
            self.assertIn(f"src/lib.rs:{line}:", errors)

    def test_public_api_legal_safety_and_literals(self):
        self.write("src/lib.rs", r'''//! Library API.
// SPDX-License-Identifier: MIT
/* Copyright (c) 2026 Example */
/// Public API.
#[inline]
pub fn example<'a>(text: &'a str) -> &'a str {
    let _ = "é https://example.net/a/* // */ \" //";
    let _ = '🎉';
    let _ = b"// bytes";
    let _ = br#"/*raw*/"#;
    let _ = r###"one "##
    // not a comment
    /* nested /* block */ */
    "###;
    // SAFETY: The allocation outlives
    // the read and has a valid first element.
    let _ = unsafe { text.as_ptr().read() };
    text
}
/** Public type. */
pub struct S {
    /// Value.
    pub value: u8,
}
impl S {
    /// Method.
    pub fn run(&self) {}
}
/// Public trait.
pub trait T {
    /// Required method.
    fn call();
}
pub enum E {
    /// Public variant.
    V,
}
// SAFETY: No thread-affine data.
unsafe impl Send for S {}
pub mod m {
    //! Public module.
    /// Public function.
    pub fn hello() {}
}
''')
        self.lint("--base", self.base, status=0)

    def test_private_docs_false_exemptions_and_nested_comments(self):
        self.write("tests/private.rs", '''//! Private helpers.
/// Hidden.
fn helper() {}
/** Crate only. */
pub(crate) struct Hidden;
//// banner
// SAFETY: fake
fn safe() {}
fn f() {
    let url = r#"https://x"#; /* nested /* inner */ outer */ // trailing
    // TODO handle unsafe
    // SAFETY:
    unsafe { work() }
}
/// Test.
#[test]
fn case() {}
pub struct S {
    /// Internal.
    field: bool,
}
impl S {
    /// Private method.
    fn hidden() {}
}
mod internal {
    //! Not an API.
}
// === section ===
''')
        errors = self.lint("--base", self.base)
        for line in (1, 2, 4, 6, 7, 10, 11, 12, 15, 19, 23, 27, 29):
            self.assertIn(f"tests/private.rs:{line}:", errors)
        self.assertEqual(errors.count("tests/private.rs:10:"), 2)
