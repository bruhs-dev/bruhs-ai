use super::{mime_guess_from_name, preview_markdown};

#[test]
fn previews_drop_raw_html_and_keep_images_as_links() {
    let body = "# Plan\n\n<script>alert(1)</script>\n\n![Chart](https://example.invalid/c.png) and **bold**";
    let markdown = preview_markdown(body);
    assert!(!markdown.contains("<script>"), "{markdown}");
    assert!(markdown.contains("[Chart](https://example.invalid/c.png)"));
    assert!(
        !markdown.contains("![Chart]"),
        "a preview never loads the image"
    );
    assert!(markdown.contains("# Plan") && markdown.contains("**bold**"));
}

#[test]
fn mime_guess_covers_common_knowledge_files() {
    assert_eq!(mime_guess_from_name("brief.PDF"), "application/pdf");
    assert_eq!(mime_guess_from_name("notes.md"), "text/markdown");
}
