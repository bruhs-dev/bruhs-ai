pub const TOKEN: &str = " more café";
pub const CODE: &str = "let orange = \"🍊\";";
pub const OUTPUT: &str = "Fixture output 42";

pub fn source(paragraphs: usize) -> String {
    let mut text = String::new();
    for index in 0..paragraphs {
        if index == paragraphs / 2 {
            text.push_str(&format!("```rust\n{CODE}\n```\n\n"));
        }
        text.push_str(&format!("Paragraph {index} with **bold words**, a [link](https://example.invalid/) and enough additional text to wrap at a narrow width.\n\n"));
    }
    text.push_str("Tail");
    text
}
