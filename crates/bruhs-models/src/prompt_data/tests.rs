use super::*;
use serde_json::{json, Value};

#[test]
fn prompt_data_round_trips_without_exposing_composer_syntax() {
    let data = json!({"@notes": "€skill $tool /run <tag> ＃ 中文 فارسی 👩‍🏫 \u{2066}line\u{0085}\u{2028}\u{2069} \\u0040"});
    let escaped = escape_json(&data.to_string());
    assert_eq!(serde_json::from_str::<Value>(&escaped).unwrap(), data);
    assert!(!escaped.contains([
        '@', '€', '$', '/', '<', '>', '\u{2066}', '\u{2069}', '\u{0085}', '\u{2028}'
    ]));
    assert!(escaped.contains("中文 فارسی 👩‍🏫"));
}
