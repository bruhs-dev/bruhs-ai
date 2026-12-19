use super::*;

#[test]
fn float_to_int_truncates_toward_zero_and_saturates() {
    assert_eq!(1.9_f64.to_i64_saturating(), 1);
    assert_eq!((-1.9_f64).to_i64_saturating(), -1);
    assert_eq!(f64::NAN.to_i64_saturating(), 0);
    assert_eq!(f64::INFINITY.to_i64_saturating(), i64::MAX);
    assert_eq!(f64::NEG_INFINITY.to_i64_saturating(), i64::MIN);
    assert_eq!(1e300_f64.to_i64_saturating(), i64::MAX);
    assert_eq!((-3.5_f64).to_u64_saturating(), 0);
    assert_eq!((-3.5_f32).to_usize_saturating(), 0);
    assert_eq!(70_000.0_f32.to_u16_saturating(), u16::MAX);
    assert_eq!(40_000.0_f32.to_i16_saturating(), i16::MAX);
    assert_eq!((-40_000.0_f32).to_i16_saturating(), i16::MIN);
    assert_eq!(300.0_f64.to_u8_saturating(), u8::MAX);
    assert_eq!(5e9_f64.to_u32_saturating(), u32::MAX);
    assert_eq!((-5e9_f64).to_i32_saturating(), i32::MIN);
    assert_eq!(2.5_f32.round().to_i32_saturating(), 3);
}

#[test]
fn clamp_to_i16_saturates_at_both_ends() {
    assert_eq!(clamp_to_i16(0), 0);
    assert_eq!(clamp_to_i16(-12_345), -12_345);
    assert_eq!(clamp_to_i16(40_000), i16::MAX);
    assert_eq!(clamp_to_i16(-40_000), i16::MIN);
    assert_eq!(clamp_to_i16(i32::MIN), i16::MIN);
}

#[test]
fn int_to_float_is_exact_in_range_and_rounds_beyond() {
    assert_eq!(16_777_216_usize.to_f32_lossy(), 16_777_216.0);
    assert_eq!(16_777_217_usize.to_f32_lossy(), 16_777_216.0);
    let max_safe = 9_007_199_254_740_991_i64;
    assert_eq!(max_safe.to_f64_lossy(), 9_007_199_254_740_991.0);
    assert_eq!((-max_safe).to_f64_lossy(), -9_007_199_254_740_991.0);
    assert_eq!(u64::MAX.to_f64_lossy(), 18_446_744_073_709_551_616.0);
    assert_eq!(u32::MAX.to_f64_lossy(), 4_294_967_295.0);
    assert_eq!(i32::MIN.to_f32_lossy(), -2_147_483_648.0);
    assert_eq!(0.1_f64.to_f32_lossy(), 0.1_f32);
}
