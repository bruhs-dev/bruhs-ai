//! How a diff review sorts and remembers files.
//!
//! The kinds come from path conventions only,
//! so a local working tree and a turn diff can share one filter. Marks are
//! the panel's own record. A later edit of the loaded hunk text is
//! [`ViewedState::Changed`] and is no longer counted as viewed.

mod path;

pub use path::classify_path;
use std::collections::BTreeMap;

/// One scope's viewed files: path to the fingerprint of the hunk text that
/// was marked. The outer key is [`review_scope_key`].
pub type ViewedBook = BTreeMap<String, BTreeMap<String, String>>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DiffFileKind {
    Code,
    Tests,
    Mocks,
    Generated,
    Docs,
}

impl DiffFileKind {
    pub fn kind_name(self) -> &'static str {
        match self {
            Self::Code => "code",
            Self::Tests => "tests",
            Self::Mocks => "mocks",
            Self::Generated => "generated",
            Self::Docs => "docs",
        }
    }
}

/// The review filter. Mocks and generated files stay under [`Self::All`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum DiffReviewFilter {
    #[default]
    All,
    Code,
    Tests,
    Docs,
}

impl DiffReviewFilter {
    pub const CHOICES: [Self; 4] = [Self::All, Self::Code, Self::Tests, Self::Docs];

    pub fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Code => "Code",
            Self::Tests => "Tests",
            Self::Docs => "Docs",
        }
    }

    pub fn includes(self, kind: DiffFileKind) -> bool {
        match self {
            Self::All => true,
            Self::Code => kind == DiffFileKind::Code,
            Self::Tests => kind == DiffFileKind::Tests,
            Self::Docs => kind == DiffFileKind::Docs,
        }
    }

    /// Shown when this filter hides every file and the scope itself is not empty.
    pub fn empty_label(self) -> &'static str {
        match self {
            Self::All => "No changes.",
            Self::Code => "No code changes.",
            Self::Tests => "No test changes.",
            Self::Docs => "No doc changes.",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ViewedState {
    Unseen,
    Viewed,
    /// A mark exists, and the loaded hunk text is no longer the marked text.
    Changed,
}

/// `project` and `scope` together name one review. A turn scope is the
/// user message id on the web and the prompting text on the desktop.
pub fn review_scope_key(project: &str, scope: &str) -> String {
    format!("{project}\u{1f}{scope}")
}

/// Stable fingerprint of the loaded hunk text. Stored as hex so a JSON
/// number never rounds it.
pub fn content_fingerprint(parts: impl IntoIterator<Item = impl AsRef<[u8]>>) -> String {
    const OFFSET: u64 = 0xcbf29ce484222325;
    const PRIME: u64 = 0x100000001b3;
    let mut hash = OFFSET;
    for part in parts {
        for byte in part.as_ref() {
            hash ^= u64::from(*byte);
            hash = hash.wrapping_mul(PRIME);
        }
        hash ^= 0xff;
        hash = hash.wrapping_mul(PRIME);
    }
    format!("{hash:016x}")
}

pub fn viewed_state(
    book: &ViewedBook,
    scope_key: &str,
    path: &str,
    fingerprint: &str,
) -> ViewedState {
    match book
        .get(scope_key)
        .and_then(|marks| marks.get(path))
        .map(String::as_str)
    {
        Some(saved) if saved == fingerprint => ViewedState::Viewed,
        Some(_) => ViewedState::Changed,
        None => ViewedState::Unseen,
    }
}

pub fn set_viewed(
    book: &mut ViewedBook,
    scope_key: &str,
    path: &str,
    fingerprint: &str,
    viewed: bool,
) {
    let marks = book.entry(scope_key.to_string()).or_default();
    if viewed {
        marks.insert(path.to_string(), fingerprint.to_string());
    } else {
        marks.remove(path);
    }
}

pub fn viewed_count(book: &ViewedBook, scope_key: &str, files: &[(&str, &str)]) -> usize {
    files
        .iter()
        .filter(|(path, fingerprint)| {
            viewed_state(book, scope_key, path, fingerprint) == ViewedState::Viewed
        })
        .count()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn review_finds_rust_test_modules_beside_their_implementation() {
        for path in [
            "crates/bruhs-models/src/calendar/regression_tests.rs",
            "crates/bruhs-peel/src/navigation/tests.rs",
            r"crates\bruhs-mobile\src\reader\service\command_tests.rs",
        ] {
            assert_eq!(
                classify_path(path),
                DiffFileKind::Tests,
                "Rust test module missing from Tests: {path}"
            );
        }
    }

    #[test]
    fn review_distinguishes_runner_conventions_from_similar_product_names() {
        for (test, product) in [
            ("src/checkpoint_test.go", "src/checkpoint.go"),
            ("jobs/test_enqueue.py", "jobs/contest_results.py"),
            ("client/people.spec.tsx", "client/specification.tsx"),
            ("mobile/InboxTests.swift", "mobile/LatestReport.swift"),
            ("cli/TestInbox.java", "cli/Testament.java"),
            ("site/test-parser.mjs", "site/attest-parser.mjs"),
            ("crates/📨/wire_tests.rs", "crates/📨/requests.rs"),
        ] {
            assert_eq!(classify_path(test), DiffFileKind::Tests, "{test}");
            assert_eq!(classify_path(product), DiffFileKind::Code, "{product}");
        }
    }

    #[test]
    fn review_resolves_conflicting_path_hints_without_reading_the_checkout() {
        use DiffFileKind::{Code, Docs, Generated, Mocks, Tests};
        for (path, expected) in [
            ("manual/First steps.asciidoc", Docs),
            ("proposal/SPEC.md", Docs),
            ("client/snapshots/shortcut.rs", Code),
            ("__snapshots__/inbox.json", Mocks),
            ("core/Cargo.lock", Generated),
            ("app/Podfile.lock", Generated),
            ("tools/pixi.lock", Generated),
            ("core/lock.rs", Code),
            ("docs/CMakeLists.txt", Code),
            ("web/robots.txt", Code),
            ("web/llms.txt", Docs),
            ("site/.well-known/security.txt", Code),
            ("notes/requirementsGathering.txt", Docs),
            ("infra/constraints.prod.txt", Code),
            ("lib/PaymentTestCase.java", Tests),
            ("app/src/NET.TEST.TS", Tests),
            ("jobs/test_.py", Code),
            ("service/Tests/plan.MD", Tests),
            ("tests/fixtures/spec.md", Mocks),
            ("fixtures/tests/launch.rs", Mocks),
            ("tests/fixtures/codec.pb.go", Generated),
            ("generated/stubs/payment.spec.ts", Generated),
            ("mock-data/generated/agent.md", Generated),
            ("testdata/codec.generated.rs", Generated),
            ("__snapshots__/menu.tsx.snap", Mocks),
            ("auth/mockSession.ts", Mocks),
            ("auth/mockingbird.ts", Code),
            ("tools/requirements-ci.txt", Code),
            ("adapters/go.work.sum", Generated),
            ("web/assets/entry.mjs.map", Generated),
            ("web/min.js", Code),
            ("web/assets/entry.min.js", Generated),
            ("tooling/contract.gen.ts", Generated),
            ("core/pb.go", Code),
            ("site/pnpm-lock.yaml", Generated),
            ("site/pnpm-lock.yaml.bak", Code),
            ("README.MD", Docs),
            ("manual/说明.txt", Docs),
            ("src/TESTING/ship.rs", Code),
            ("src/δ/Makefile", Code),
            ("", Code),
        ] {
            assert_eq!(classify_path(path), expected, "{path}");
            assert_eq!(classify_path(&path.replace('/', "\\")), expected, "{path}");
        }
    }

    #[test]
    fn review_filter_counts_preserve_marks_across_all_only_files() {
        use DiffReviewFilter::{All, Code, Docs, Tests};
        let patch = [
            ("core/parse.rs", "1"),
            ("core/parse_tests.rs", "2"),
            ("tests/fixtures/reply.json", "3"),
            ("web/package-lock.json", "4"),
            ("docs/release.md", "5"),
            ("scripts/test_bundle.py", "6"),
        ];
        let mut marks = ViewedBook::new();
        for &(path, fingerprint) in &patch[1..4] {
            set_viewed(&mut marks, "turn", path, fingerprint, true);
        }
        let counts = |filter: DiffReviewFilter| {
            let visible: Vec<_> = patch
                .iter()
                .copied()
                .filter(|(path, _)| filter.includes(classify_path(path)))
                .collect();
            (visible.len(), viewed_count(&marks, "turn", &visible))
        };
        assert_eq!(counts(All), (6, 3));
        assert_eq!(counts(Tests), (2, 1));
        assert_eq!(counts(Docs), (1, 0));
        assert_eq!(counts(Code), (1, 0));
        assert_eq!(counts(All), (6, 3));
    }

    #[test]
    fn review_empty_filter_does_not_clear_a_viewed_file() {
        use DiffReviewFilter::{All, Tests};
        let files = [
            ("app/manifest.json", "a"),
            ("tests/fixtures/list.json", "b"),
        ];
        let mut marks = ViewedBook::new();
        set_viewed(&mut marks, "patch", files[0].0, files[0].1, true);
        let visible = |filter: DiffReviewFilter| {
            files
                .into_iter()
                .filter(move |(path, _)| filter.includes(classify_path(path)))
                .collect::<Vec<_>>()
        };
        assert!(visible(Tests).is_empty());
        assert_eq!(viewed_count(&marks, "patch", &visible(Tests)), 0);
        assert_eq!(visible(All), files);
        assert_eq!(viewed_count(&marks, "patch", &visible(All)), 1);
    }

    #[test]
    fn a_changed_hunk_is_no_longer_viewed() {
        let key = review_scope_key("/repo", "uncommitted");
        let mut book = ViewedBook::new();
        let marked = content_fingerprint(["old"]);
        set_viewed(&mut book, &key, "src/a.rs", &marked, true);
        assert_eq!(
            viewed_state(&book, &key, "src/a.rs", &marked),
            ViewedState::Viewed
        );
        let edited = content_fingerprint(["new"]);
        assert_ne!(marked, edited);
        assert_eq!(
            viewed_state(&book, &key, "src/a.rs", &edited),
            ViewedState::Changed
        );
        assert_eq!(
            viewed_count(&book, &key, &[("src/a.rs", edited.as_str())]),
            0
        );
        set_viewed(&mut book, &key, "src/a.rs", &marked, false);
        assert_eq!(
            viewed_state(&book, &key, "src/a.rs", &marked),
            ViewedState::Unseen
        );
    }

    #[test]
    fn the_filter_keeps_mocks_and_generated_files_on_all() {
        assert!(DiffReviewFilter::All.includes(DiffFileKind::Mocks));
        assert!(DiffReviewFilter::All.includes(DiffFileKind::Generated));
        assert!(!DiffReviewFilter::Code.includes(DiffFileKind::Mocks));
        assert!(DiffReviewFilter::Code.includes(DiffFileKind::Code));
        assert!(DiffReviewFilter::Docs.includes(DiffFileKind::Docs));
        assert!(!DiffReviewFilter::Tests.includes(DiffFileKind::Docs));
    }
}
