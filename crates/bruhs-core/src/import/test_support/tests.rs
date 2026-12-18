use super::assert_scales_linearly;

fn work(n: usize) -> u64 {
    (0..n).fold(0_u64, |sum, i| {
        std::hint::black_box(sum.wrapping_add(u64::try_from(i).unwrap_or(0)))
    })
}

#[test]
fn linear_work_passes() {
    assert_scales_linearly(
        "linear work",
        1_000,
        |n| n,
        |n| {
            std::hint::black_box(work(*n));
        },
    );
}

#[test]
#[should_panic(expected = "isn't linear")]
fn quadratic_work_fails() {
    assert_scales_linearly(
        "quadratic work",
        100,
        |n| n,
        |n| {
            for _ in 0..*n {
                std::hint::black_box(work(*n));
            }
        },
    );
}
