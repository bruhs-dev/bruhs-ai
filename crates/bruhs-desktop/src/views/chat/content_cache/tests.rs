use super::{BoundedCache, ContentBlockCache, PreparedBlock};

#[test]
fn math_preference_keeps_the_original_inline_source_and_rebuilds_cached_messages() {
    let mut cache = ContentBlockCache::default();
    let raw = "Use $x^2$ here.";
    assert!(cache
        .blocks(0, raw, false)
        .iter()
        .any(|(_, block)| matches!(block, PreparedBlock::Math { .. })));
    assert!(cache.set_render_math(false));
    let blocks = cache.blocks(0, raw, false);
    assert!(matches!(&blocks[..], [(_, PreparedBlock::Markdown(text))] if text.as_ref() == raw));
    assert!(cache.set_render_math(true));
    assert!(cache
        .blocks(0, raw, false)
        .iter()
        .any(|(_, block)| matches!(block, PreparedBlock::Math { .. })));
}

#[test]
fn bounded_cache_evicts_the_least_recently_used_entry() {
    let mut cache = BoundedCache::new(2);
    cache.insert("a", 1);
    cache.insert("b", 2);
    assert_eq!(cache.get(&"a"), Some(1));
    cache.insert("c", 3);
    assert_eq!(cache.len(), 2);
    assert_eq!(cache.get(&"b"), None, "b was least recently used");
    assert_eq!(cache.get(&"a"), Some(1));
    assert_eq!(cache.get(&"c"), Some(3));
}

#[test]
fn bounded_cache_never_grows_past_capacity() {
    let mut cache = BoundedCache::new(8);
    for n in 0..1_000 {
        cache.insert(n, n);
    }
    assert_eq!(cache.len(), 8);
}

#[test]
fn unchanged_messages_are_not_rebuilt() {
    let cache = ContentBlockCache::default();
    let first = cache.blocks(0, "Hello **world**", false);
    let again = cache.blocks(0, "Hello **world**", false);
    assert!(std::rc::Rc::ptr_eq(&first, &again));
    assert_eq!(cache.builds.get(), 1);

    cache.blocks(0, "Hello **world**!", false);
    assert_eq!(cache.builds.get(), 2, "new text rebuilds");
    cache.blocks(0, "Hello **world**!", true);
    assert_eq!(cache.builds.get(), 3, "a streaming change rebuilds");
    assert!(matches!(
        cache.blocks(1, "", false).first(),
        None | Some((0, PreparedBlock::Markdown(_)))
    ));
}

#[test]
fn truncate_forgets_messages_past_the_end() {
    let cache = ContentBlockCache::default();
    cache.blocks(0, "zero", false);
    cache.blocks(1, "one", false);
    cache.truncate(1);
    cache.blocks(0, "zero", false);
    assert_eq!(cache.builds.get(), 2);
    cache.blocks(1, "one", false);
    assert_eq!(cache.builds.get(), 3);
}

#[test]
fn rich_block_identity_survives_later_streamed_prose() {
    let cache = ContentBlockCache::default();
    let raw = "```bruhs-html Counter\n<button>0</button>\n```";
    let first = cache.blocks(0, raw, true);
    let appended = cache.blocks(0, &format!("{raw}\n\nAdditional prose."), true);
    let Some((
        _,
        PreparedBlock::Rich {
            identity: original, ..
        },
    )) = first.first()
    else {
        panic!("closed HTML should render")
    };
    let Some((
        _,
        PreparedBlock::Rich {
            identity: later, ..
        },
    )) = appended.first()
    else {
        panic!("later prose should preserve HTML")
    };
    assert_eq!(original, later);
}
