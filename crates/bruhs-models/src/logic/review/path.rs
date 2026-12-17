use super::DiffFileKind::{self, Code, Docs, Generated, Mocks, Tests};

pub fn classify_path(path: &str) -> DiffFileKind {
    let mut parts = path.rsplit(['/', '\\']).filter(|s| !s.is_empty());
    let mut kind = filename(parts.next().unwrap_or_default());
    for parent in parts {
        if kind == Generated {
            break;
        }
        let folder = parent
            .strip_prefix("__")
            .and_then(|name| name.strip_suffix("__"))
            .unwrap_or(parent);
        if folder.eq_ignore_ascii_case("generated") {
            return Generated;
        }
        if support_word(folder) || named(parent, &["__snapshots__", "testdata"]) {
            kind = Mocks;
        } else if kind != Mocks
            && named(
                folder,
                &["test", "tests", "spec", "specs", "cypress", "e2e"],
            )
        {
            kind = Tests;
        }
    }
    kind
}

fn named(value: &str, choices: &[&str]) -> bool {
    choices
        .iter()
        .any(|candidate| value.eq_ignore_ascii_case(candidate))
}

fn support_word(value: &str) -> bool {
    let singular = value.strip_suffix(['s', 'S']).unwrap_or(value);
    named(singular, &["fixture", "mock", "stub", "fake"])
}

fn support_file(stem: &str) -> bool {
    let first = stem.split(['.', '_', '-']).next().unwrap_or_default();
    let camel = first.split(char::is_uppercase).next().unwrap_or_default();
    support_word(first)
        || support_word(camel)
        || stem
            .rsplit_once('.')
            .is_some_and(|(_, tag)| support_word(tag))
}

fn build_output(stem: &str, extension: &str) -> bool {
    let tag = stem.rsplit_once('.').map(|(_, tag)| tag);
    match extension {
        "lock" => true,
        "lockfile" => stem == "gradle",
        "lockb" => stem == "bun",
        "json" => matches!(stem, "package-lock" | "npm-shrinkwrap" | "packages.lock"),
        "yaml" => stem == "pnpm-lock",
        "sum" => matches!(stem, "go" | "go.work"),
        "map" => matches!(tag, Some("js" | "css" | "mjs" | "cjs")),
        "js" | "css" | "mjs" | "cjs" => tag == Some("min"),
        "go" | "cc" | "h" => tag == Some("pb"),
        "py" => stem.ends_with("_pb2") || stem.ends_with("_pb2_grpc"),
        "dart" => tag == Some("g"),
        _ => false,
    }
}

fn class_suite(stem: &str, extension: &str) -> bool {
    let suffix = ["Test", "Tests", "TestCase", "Spec"]
        .iter()
        .any(|word| stem.ends_with(word));
    match extension {
        "java" | "kt" | "scala" | "groovy" => {
            suffix
                || stem
                    .strip_prefix("Test")
                    .is_some_and(|s| s.starts_with(char::is_uppercase))
        }
        "swift" | "m" | "mm" | "cs" | "php" => suffix,
        _ => false,
    }
}

fn test_source(base: &str, extension: &str) -> bool {
    let tag = base.rsplit_once(['.', '_']).map(|(_, tag)| tag);
    let rust_module = extension == "rs" && (base == "tests" || tag == Some("tests"));
    let tagged_test = matches!(tag, Some("test" | "spec" | "e2e"));
    if rust_module || tagged_test {
        return true;
    }
    match extension {
        "py" => base == "conftest" || base.strip_prefix("test_").is_some_and(|s| !s.is_empty()),
        "js" | "jsx" | "ts" | "tsx" | "mjs" | "cjs" | "mts" | "cts" => {
            matches!(base, "jest.setup" | "vitest.setup" | "test" | "spec")
                || base.starts_with("test-")
                || base.ends_with("-test")
        }
        _ => false,
    }
}

fn lowercase(value: &str) -> std::borrow::Cow<'_, str> {
    if value.bytes().any(|b| b.is_ascii_uppercase()) {
        value.to_ascii_lowercase().into()
    } else {
        value.into()
    }
}

fn filename(name: &str) -> DiffFileKind {
    let Some((stem, ext)) = name.rsplit_once('.') else {
        return Code;
    };
    if stem.is_empty() || ext.is_empty() {
        return Code;
    }
    let base = lowercase(stem);
    let extension = lowercase(ext);
    let (base, extension) = (base.as_ref(), extension.as_ref());
    if build_output(base, extension)
        || base
            .split('.')
            .skip(1)
            .any(|s| matches!(s, "gen" | "generated"))
    {
        return Generated;
    }
    if extension == "snap" || support_file(stem) {
        return Mocks;
    }
    if test_source(base, extension) || class_suite(stem, extension) {
        return Tests;
    }
    match extension {
        "md" | "mdx" | "markdown" | "rst" | "adoc" | "asciidoc" => Docs,
        "txt" => {
            let family = base.split(['.', '-', '_']).next().unwrap_or_default();
            if matches!(family, "requirements" | "constraints")
                || matches!(base, "cmakelists" | "robots" | "security")
            {
                Code
            } else {
                Docs
            }
        }
        _ => Code,
    }
}
