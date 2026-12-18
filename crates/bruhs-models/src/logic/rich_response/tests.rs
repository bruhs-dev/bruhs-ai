use super::*;

#[test]
fn immutable_media_rewrite_preserves_fence_boundaries_and_examples() {
    let bindings = std::collections::BTreeMap::from([
        ("output.png".into(), "/saved/immutable.png".into()),
        ("poster.png".into(), "/saved/poster.png".into()),
    ]);
    for newline in ["\n", "\r\n"] {
        let input=format!("```bruhs-media{newline}{{\"kind\":\"video\",\"src\":\"output.png\",\"poster\":\"poster.png\"}}{newline}```{newline}Following prose{newline}");
        let output = rewrite_response_media(&input, &bindings);
        let blocks = response_blocks(&output, false);
        assert!(
            matches!(&blocks[0],ResponseBlock::Media(media)if media.src=="/saved/immutable.png"&&media.poster.as_deref()==Some("/saved/poster.png"))
        );
        assert!(
            matches!(blocks.last(),Some(ResponseBlock::Markdown(text))if text.contains("Following prose"))
        );
    }
    let example = "```markdown\n![Example](output.png)\n```";
    assert_eq!(rewrite_response_media(example, &bindings), example);
    let table = "| Photo |\n| --- |\n| ![Photo](output.png) |";
    let output = rewrite_response_media(table, &bindings);
    assert!(output.contains("| ![Photo](</saved/immutable.png>) |"));
}

#[test]
fn closed_interactive_fences_render_without_running_partial_scripts() {
    let open =
        "Before\n\n```bruhs-html\n<button onclick=\"this.textContent='Done'\">Try</button>\n";
    assert_eq!(
        response_blocks(open, true),
        vec![ResponseBlock::Markdown(open.into())]
    );
    let closed = format!("{open}```\n\nAfter");
    let blocks = response_blocks(&closed, false);
    assert!(matches!(&blocks[1], ResponseBlock::Html(block) if block.html.contains("onclick=")));
    assert_eq!(
        blocks.last(),
        Some(&ResponseBlock::Markdown("\n\nAfter".into()))
    );
}

#[test]
fn normal_code_examples_and_incomplete_fences_never_execute() {
    for source in [
        "```html\n<button onclick=\"alert(1)\">Example</button>\n```",
        "````text\n```bruhs-html\n<script>run()</script>\n```\n````",
        "```bruhs-html\n<script>run()</script>",
        "~~~bruhs-html\n<script>run()</script>\n~~",
        "```bruhs-html\n<script>run()</script>\n> ```",
        "```bruhs-html\n<script>run()</script>\n    ```",
        "```bruhs-html\n<script>run()</script>\n\t```",
        "```bruhs-html\n<script>run()</script>\n \t```",
        "```bruhs-html\n<script>run()</script>\n\u{a0}```",
    ] {
        for streaming in [true, false] {
            assert_eq!(
                response_blocks(source, streaming),
                vec![ResponseBlock::Markdown(source.into())],
                "{source}"
            );
        }
    }
}

#[test]
fn explicit_media_and_markdown_media_keep_order_and_descriptions() {
    let source = "Before\n\n![Photo](output/photo.png)\n\n[Watch demo](output/demo.mp4)\n\n```bruhs-media\n{\"kind\":\"audio\",\"src\":\"audio.wav\",\"title\":\"Listen\"}\n```\n\nAfter";
    let blocks = response_blocks(source, false);
    let media: Vec<_> = blocks
        .iter()
        .filter_map(|b| {
            if let ResponseBlock::Media(m) = b {
                Some((m.kind, m.src.as_str(), m.title.as_str()))
            } else {
                None
            }
        })
        .collect();
    assert_eq!(
        media,
        vec![
            (MediaKind::Image, "output/photo.png", "Photo"),
            (MediaKind::Video, "output/demo.mp4", "Watch demo"),
            (MediaKind::Audio, "audio.wav", "Listen")
        ]
    );
    assert_eq!(
        blocks.first(),
        Some(&ResponseBlock::Markdown("Before\n\n".into()))
    );
    assert!(
        matches!(blocks.last(), Some(ResponseBlock::Markdown(text)) if text.ends_with("After"))
    );
}

#[test]
fn invalid_media_is_visible_and_cannot_become_executable_content() {
    for json in [
        "{\"kind\":\"image\",\"src\":\"javascript:alert(1)\"}",
        "{\"kind\":\"image\",\"src\":\"data:text/html,<script>run()</script>\"}",
        "{\"kind\":\"video\",\"src\":\"\"}",
        "{\"kind\":\"iframe\",\"src\":\"https://example.com\"}",
        "not JSON",
    ] {
        assert!(matches!(
            response_blocks(&format!("```bruhs-media\n{json}\n```"), false).as_slice(),
            [ResponseBlock::Error { .. }]
        ));
    }
}

#[test]
fn inline_links_code_and_images_do_not_eat_other_markdown() {
    let source = "`![not an image](x.png)`\n[Guide](docs.md)";
    assert_eq!(
        response_blocks(source, false),
        vec![ResponseBlock::Markdown(source.into())]
    );
}

#[test]
fn linked_images_and_raw_html_cannot_bypass_the_media_gate() {
    let source = "[![Preview](https://example.com/image.png)](https://example.com)";
    assert!(
        matches!(response_blocks(source, false).as_slice(), [ResponseBlock::Media(media)] if media.src == "https://example.com/image.png")
    );
    let source = "Before <img src=\"https://example.com/tracker.png\"> after\n\n```html\n<img src=\"example.png\">\n```";
    let safe = markdown_without_raw_html(source);
    assert!(!safe.contains("tracker.png"));
    assert!(safe.contains("<img src=\"example.png\">"));
    assert!(safe.starts_with("Before  after"));
}

#[test]
fn nested_media_preserves_its_markdown_container() {
    for source in [
        "| Label | Photo |\n| --- | --- |\n| Before | ![Photo](https://example.com/p.png) |",
        "**before ![Photo](p.png) after**",
        "**before\n![Photo](p.png)\nafter**",
        "- ![Photo](p.png)",
        "> ![Photo](p.png)",
    ] {
        assert_eq!(
            response_blocks(source, false),
            vec![ResponseBlock::Markdown(source.into())]
        );
        assert!(!markdown_without_raw_html(source).contains("!["));
    }
}

#[test]
fn reference_links_still_resolve_across_a_media_block() {
    let source =
        "[Guide][guide]\n\n![Photo](photo.png)\n\nTail\n\n[guide]: /docs \"Documentation\"";
    for block in response_blocks(source, false) {
        if let ResponseBlock::Markdown(text) = block {
            if text.contains("[Guide][guide]") {
                assert!(Parser::new(&text).any(|event| matches!(event, Event::Start(Tag::Link {dest_url, ..}) if dest_url.as_ref() == "/docs")));
            }
        }
    }
}

#[test]
fn rich_blocks_remain_equal_as_trailing_tokens_arrive() {
    let initial = "```bruhs-html Counter\n<button>Count</button>\n```";
    let blocks = response_blocks(initial, true);
    let extended = response_blocks(&format!("{initial}\n\nMore text"), true);
    assert_eq!(blocks.first(), extended.first());
    assert!(matches!(&blocks[0], ResponseBlock::Html(block) if block.title == "Counter"));
}

#[test]
fn media_paths_are_encoded_once_and_bound_to_the_callers_project() {
    assert_eq!(media_url("http://localhost:3001/", "file:///tmp/my%20photo.png", Some("/work/tree & branch")), "http://localhost:3001/api/agent/media?path=%2Ftmp%2Fmy%20photo%2Epng&project=%2Fwork%2Ftree%20%26%20branch");
    assert_eq!(
        media_url("", "https://example.com/image.png", None),
        "https://example.com/image.png"
    );
    assert_eq!(
        media_url("", "//example.com/video.mp4", None),
        "https://example.com/video.mp4"
    );
    assert!(media_is_remote("HTTPS://example.com/image.png"));
    assert!(!media_is_remote("/output/image.png"));
}

#[test]
fn interactive_documents_enforce_policy_before_untrusted_markup() {
    let html = "<meta http-equiv=\"Content-Security-Policy\" content=\"default-src *\"><script>window.parent.document.body.remove()</script>";
    let doc = interactive_document(html);
    assert!(doc.find(INTERACTIVE_CSP).unwrap() < doc.find(html).unwrap());
    assert!(INTERACTIVE_CSP.contains("connect-src 'none'"));
    assert!(INTERACTIVE_HOST.contains("'sandbox', 'allow-scripts'"));
    assert!(!INTERACTIVE_HOST.contains("allow-same-origin"));
    let url = interactive_url("http://localhost:3001", html);
    let (route, fragment) = url.split_once('#').unwrap();
    assert_eq!(route, "http://localhost:3001/api/agent/rich-response");
    assert_eq!(percent_decode_str(fragment).decode_utf8().unwrap(), doc);
}
