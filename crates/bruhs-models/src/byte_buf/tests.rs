use serde::{Deserialize, Serialize};

#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct Blob {
    #[serde(with = "super")]
    bytes: Vec<u8>,
}

#[test]
fn json_round_trips_and_reads_legacy_forms() {
    let blob = Blob {
        bytes: vec![0, 1, 254, 255],
    };
    let json = serde_json::to_string(&blob).unwrap();
    // serde_json writes bytes as an array of numbers.
    assert_eq!(json, r#"{"bytes":[0,1,254,255]}"#);
    assert_eq!(serde_json::from_str::<Blob>(&json).unwrap(), blob);
    let text: Blob = serde_json::from_str(r#"{"bytes":"hé"}"#).unwrap();
    assert_eq!(text.bytes, "hé".as_bytes());
    assert!(serde_json::from_str::<Blob>(r#"{"bytes":[256]}"#).is_err());
    assert!(serde_json::from_str::<Blob>(r#"{"bytes":[-1]}"#).is_err());
    assert!(serde_json::from_str::<Blob>(r#"{"bytes":{}}"#).is_err());
    let empty: Blob = serde_json::from_str(r#"{"bytes":[]}"#).unwrap();
    assert!(empty.bytes.is_empty());
}
