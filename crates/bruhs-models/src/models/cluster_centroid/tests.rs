use super::*;

#[test]
fn serde_roundtrip() {
    let c = ClusterCentroid {
        cluster_label: "them_1".into(),
        embedding: vec![0.1, 0.2, 0.3],
        first_seen_ms: 1234,
    };
    let json = serde_json::to_string(&c).unwrap();
    let back: ClusterCentroid = serde_json::from_str(&json).unwrap();
    assert_eq!(back, c);
}

#[test]
fn centroids_file_roundtrip() {
    let f = CentroidsFile {
        linking_threshold: 0.85,
        linking_auto: false,
        centroids: vec![ClusterCentroid {
            cluster_label: "them_1".into(),
            embedding: vec![0.5, 0.5],
            first_seen_ms: 0,
        }],
    };
    let json = serde_json::to_string(&f).unwrap();
    let back: CentroidsFile = serde_json::from_str(&json).unwrap();
    assert!((back.linking_threshold - 0.85).abs() < f32::EPSILON);
    assert!(!back.linking_auto);
    assert_eq!(back.centroids.len(), 1);
}

#[test]
fn centroids_file_defaults() {
    let f: CentroidsFile = serde_json::from_str(r#"{"centroids":[]}"#).unwrap();
    assert!((f.linking_threshold - 0.75).abs() < f32::EPSILON);
    assert!(f.linking_auto);
}
