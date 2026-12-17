use std::{env, fs, ops::Range};
use syn::{Item, ItemFn};

fn is_test(function: &ItemFn) -> bool {
    function.attrs.iter().any(|attr| {
        let path = attr.path();
        path.is_ident("test")
            || (path.segments.len() == 2
                && (path.segments[0].ident == "tokio" || path.segments[0].ident == "gpui")
                && path.segments[1].ident == "test")
    })
}

fn span(function: &ItemFn) -> Range<usize> {
    let start = function.attrs[0].pound_token.span.byte_range().start;
    start..function.block.brace_token.span.close().byte_range().end
}

fn candidates(items: &[Item], prefix: &str, name: &str, found: &mut Vec<(String, Range<usize>)>) {
    for item in items {
        match item {
            Item::Mod(module) => {
                if let Some((_, children)) = &module.content {
                    candidates(
                        children,
                        &format!("{prefix}{}::", module.ident),
                        name,
                        found,
                    );
                }
            }
            Item::Fn(function) if is_test(function) => {
                let path = format!("{prefix}{}", function.sig.ident);
                if name == path || name.ends_with(&format!("::{path}")) {
                    found.push((path, span(function)));
                }
            }
            _ => {}
        }
    }
}

fn destination(file: &syn::File, len: usize, path: &str) -> Result<Range<usize>, String> {
    let mut items = &file.items;
    let mut end = len;
    let mut names: Vec<_> = path.split("::").collect();
    let leaf = names.pop().ok_or("Empty test path")?;
    for name in names {
        let modules: Vec<_> = items
            .iter()
            .filter_map(|item| match item {
                Item::Mod(module) if module.ident == name => module.content.as_ref(),
                _ => None,
            })
            .collect();
        let [(braces, children)] = modules.as_slice() else {
            return Err(format!(
                "Expected one inline module {name} in the original file"
            ));
        };
        end = braces.span.close().byte_range().start;
        items = children;
    }
    let mut tests = items.iter().filter_map(|item| match item {
        Item::Fn(function) if function.sig.ident == leaf && is_test(function) => {
            Some(span(function))
        }
        _ => None,
    });
    let result = tests.next().unwrap_or(end..end);
    if tests.next().is_some() {
        return Err(format!("Ambiguous original test {path}"));
    }
    Ok(result)
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = env::args().skip(1).collect();
    let [original, proposed, name] = args.as_slice() else {
        return Err("Expected original file, proposed file and full test name".into());
    };
    let old = fs::read_to_string(original)?;
    let new = fs::read_to_string(proposed)?;
    for source in [&old, &new] {
        if source.starts_with('\u{feff}')
            || (source.starts_with("#!") && !source.starts_with("#!["))
        {
            return Err("Unsupported byte order mark or shebang in test source".into());
        }
    }
    let mut found = Vec::new();
    candidates(&syn::parse_file(&new)?.items, "", name, &mut found);
    let [(path, source)] = found.as_slice() else {
        return Err(format!(
            "Expected one #[test], #[tokio::test] or #[gpui::test] function for {name}"
        )
        .into());
    };
    let target = destination(&syn::parse_file(&old)?, old.len(), path)?;
    println!(
        "[{}, {}, {}, {}]",
        target.start, target.end, source.start, source.end
    );
    Ok(())
}

#[test]
fn recognizes_tokio_tests_without_matching_other_attributes() {
    let file = syn::parse_file(
        "#[tokio::test(flavor = \"current_thread\")] async fn restart() {}
         #[other::test] fn restart() {}",
    )
    .unwrap();
    let mut found = Vec::new();
    candidates(&file.items, "", "tests::restart", &mut found);
    assert_eq!(found.len(), 1);
    assert_eq!(destination(&file, 0, "restart").unwrap(), found[0].1);
}

#[test]
fn recognizes_the_desktop_workflow_test_and_its_original_span() {
    let source = "#[gpui::test] fn search(cx: &mut gpui::TestAppContext) {}";
    let file = syn::parse_file(source).unwrap();
    let mut found = Vec::new();
    candidates(&file.items, "", "settings::search", &mut found);
    assert_eq!(found, vec![("search".to_owned(), 0..source.len())]);
    assert_eq!(
        destination(&file, source.len(), "search").unwrap(),
        0..source.len()
    );
}
