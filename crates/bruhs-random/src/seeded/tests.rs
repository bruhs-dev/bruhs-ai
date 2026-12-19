use super::*;

/// Pinned by rand 0.9's output (bench/native-parity checks millions more
/// words and samples).
#[test]
fn matches_rand_0_9_std_rng_for_known_seeds() {
    let mut rng = StdRng::seed_from_u64(0);
    let words: Vec<u32> = (0..4).map(|_| rng.next_u32()).collect();
    assert_eq!(words, RAND_SEED0_FIRST_WORDS);
    let mut rng = StdRng::seed_from_u64(42);
    let picks: Vec<usize> = (0..8).map(|_| rng.random_range(0..10)).collect();
    assert_eq!(picks, RAND_SEED42_RANGE10);
}

#[test]
fn u64_reads_straddle_a_refill_like_block_rng() {
    let mut a = StdRng::seed_from_u64(7);
    let mut b = StdRng::seed_from_u64(7);
    let words: Vec<u32> = (0..130).map(|_| a.next_u32()).collect();
    // 63 words, then a u64 from the last word plus the next buffer's first.
    for word in &words[..63] {
        assert_eq!(b.next_u32(), *word);
    }
    assert_eq!(b.next_u64(), join_u32(words[64], words[63]));
    assert_eq!(b.next_u32(), words[65]);
}

#[test]
#[should_panic(expected = "cannot sample empty range")]
fn empty_range_panics() {
    let _ = StdRng::seed_from_u64(1).random_range(3..3);
}

#[test]
fn debug_hides_the_key() {
    assert_eq!(format!("{:?}", StdRng::seed_from_u64(1)), "StdRng { .. }");
}

// Recorded from rand 0.9.4 (`StdRng::seed_from_u64`, `next_u32`,
// `random_range(0..10)`) before the crate was removed.
const RAND_SEED0_FIRST_WORDS: [u32; 4] =
    [3_442_241_407, 3_140_108_210, 2_384_947_579, 3_321_986_196];
const RAND_SEED42_RANGE10: [usize; 8] = [1, 5, 2, 5, 8, 6, 9, 4];
