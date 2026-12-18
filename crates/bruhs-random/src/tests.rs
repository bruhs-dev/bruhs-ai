use super::*;

#[test]
fn fills_large_and_empty_buffers() {
    // Large enough to cross every backend's per-call limit (getentropy
    // takes 256 bytes, getRandomValues 65536).
    let mut big = vec![0_u8; 200_000];
    fill(&mut big);
    let zeros = big.iter().filter(|&&byte| byte == 0).count();
    // Expected ~781; a buffer the generator never touched is all zeros.
    assert!(zeros < 2_000, "{zeros} zero bytes in 200000");
    fill(&mut []);
    try_fill(&mut []).unwrap();
}

#[test]
fn values_differ_between_calls() {
    assert_ne!(u128(), u128());
    assert_ne!(array::<32>(), array::<32>());
}

#[test]
fn below_stays_in_range_and_covers_it() {
    let mut seen = [0_u32; 66];
    for _ in 0..20_000 {
        seen[below(66)] += 1;
    }
    // Each bucket expects ~303; none may be empty or wildly off.
    assert!(
        seen.iter().all(|&count| (150..500).contains(&count)),
        "{seen:?}"
    );
    assert_eq!(below(1), 0);
}

#[test]
#[should_panic(expected = "range is empty")]
fn below_zero_panics() {
    let _ = below(0);
}

#[test]
fn error_converts_to_io_error_with_its_kind() {
    let error = Error(std::io::Error::from(std::io::ErrorKind::Unsupported));
    let io: std::io::Error = error.into();
    assert_eq!(io.kind(), std::io::ErrorKind::Unsupported);
    assert!(io.to_string().contains("random source failed"));
}
