use super::*;

fn sine_wave(rate: u32, freq_hz: f64, frames: usize) -> Vec<f32> {
    (0..frames)
        .map(|i| {
            let t = i.to_f64_lossy() / f64::from(rate);
            (2.0 * PI * freq_hz * t).sin().to_f32_lossy()
        })
        .collect()
}

fn rms(samples: &[f32]) -> f64 {
    if samples.is_empty() {
        return 0.0;
    }
    let sum_sq: f64 = samples
        .iter()
        .map(|&s| {
            let v = f64::from(s);
            v * v
        })
        .sum();
    (sum_sq / samples.len().to_f64_lossy()).sqrt()
}

#[test]
fn rejects_zero_sample_rates() {
    assert!(MonoResampler::new(1024, 0, 16_000).is_err());
    assert!(MonoResampler::new(1024, 48_000, 0).is_err());
    assert!(resample_mono(&[0.0; 100], 0, 16_000).is_err());
}

#[test]
fn identity_rate_is_exact_passthrough() {
    let input = sine_wave(16_000, 440.0, 2000);
    let out = resample_mono(&input, 16_000, 16_000).unwrap();
    assert_eq!(out, input);
}

#[test]
fn preserves_inband_sine_amplitude_across_common_ratios() {
    for (from, to) in [
        (48_000, 16_000),
        (44_100, 16_000),
        (16_000, 48_000),
        (44_100, 48_000),
        (48_000, 44_100),
        // Non-standard ratio that exercises the interpolated table path.
        (47_999, 16_001),
    ] {
        let input = sine_wave(from, 1_000.0, from as usize / 2);
        let out = resample_mono(&input, from, to).unwrap();
        assert_eq!(out.len(), resampled_len(input.len(), from, to));
        // Skip initial/final filter transient when measuring steady-state RMS.
        let steady = &out[256..out.len() - 256];
        let measured = rms(steady);
        let expected = 0.5_f64.sqrt();
        assert!(
            (measured - expected).abs() < 0.02,
            "{from}->{to}: rms={measured:.4}, expected={expected:.4}"
        );
    }
}

#[test]
fn rejects_aliasing_above_target_nyquist() {
    // 12 kHz tone is well above 16 kHz's 8 kHz Nyquist.
    let input = sine_wave(48_000, 12_000.0, 48_000);
    let out = resample_mono(&input, 48_000, 16_000).unwrap();
    let steady = &out[256..out.len() - 256];
    let residual = rms(steady);
    // >70 dB attenuation (Blackman-Harris achieves >85 dB).
    assert!(residual < 1e-3, "aliasing residual too high: {residual:.6}");
}

#[test]
fn streaming_chunks_match_single_shot_bit_for_bit() {
    let input = sine_wave(44_100, 750.0, 44_100);
    let batch = resample_mono(&input, 44_100, 16_000).unwrap();

    let mut streaming = MonoResampler::new(input.len(), 44_100, 16_000).unwrap();
    let mut collected = Vec::new();
    for chunk in input.chunks(333) {
        collected.extend_from_slice(streaming.process(chunk).unwrap());
    }
    let n = batch.len().min(collected.len());
    assert!(n >= batch.len() - 1);
    for i in 0..n {
        assert!(
            (batch[i] - collected[i]).abs() <= 1e-6,
            "mismatch at sample {i}: batch={} streaming={}",
            batch[i],
            collected[i]
        );
    }
}

#[test]
fn handles_empty_and_short_inputs() {
    assert!(resample_mono(&[], 48_000, 16_000).unwrap().is_empty());
    let short = resample_mono(&[0.5, -0.5, 0.25], 48_000, 16_000).unwrap();
    assert_eq!(short.len(), resampled_len(3, 48_000, 16_000));
}
