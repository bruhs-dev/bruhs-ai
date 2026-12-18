use super::*;

#[test]
fn serde_roundtrip() {
    let obs = OcrObservation {
        text: "Alice".to_string(),
        bbox: OcrBoundingBox {
            x: 0.1,
            y: 0.2,
            w: 0.3,
            h: 0.04,
        },
        confidence: 0.95,
        timestamp_ms: 5000,
    };
    let json = serde_json::to_string(&obs).unwrap();
    let back: OcrObservation = serde_json::from_str(&json).unwrap();
    assert_eq!(back, obs);
}

#[test]
fn default_confidence_range() {
    let obs = OcrObservation {
        text: "Bob".to_string(),
        bbox: OcrBoundingBox {
            x: 0.0,
            y: 0.0,
            w: 1.0,
            h: 1.0,
        },
        confidence: 0.8,
        timestamp_ms: 0,
    };
    assert!(obs.confidence >= 0.0 && obs.confidence <= 1.0);
}
