use super::*;
use bruhs_models::num::ToFloatLossy;
use bruhs_os::temp::TempDir;

// The whole-file implementation this streaming mixer replaced, kept as the
// reference its output must match.
/// Mix two mono WAVs into one. If `sys_path` doesn't exist (mic-only
/// session), copy `mic_path` to `out_path`.
fn reference_mix(mic_path: &Path, sys_path: &Path, out_path: &Path) -> Result<(), MixError> {
    let mic_samples = read_pcm_i16(mic_path)?;
    if !sys_path.exists() {
        // Mic-only — passthrough.
        let mut source = std::fs::File::open(mic_path)?;
        let mut target = std::fs::File::create(out_path)?;
        std::io::copy(&mut source, &mut target)?;
        target.sync_all()?;
        return Ok(());
    }
    let sys_samples = read_pcm_i16(sys_path)?;

    // Resample sys to mic's rate if they differ.
    let sys_resampled = if sys_samples.spec.sample_rate == mic_samples.spec.sample_rate {
        sys_samples.data
    } else {
        resample(
            &sys_samples.data,
            sys_samples.spec.sample_rate,
            mic_samples.spec.sample_rate,
        )?
    };

    // Equal-weight sum with soft clip via i32 intermediate.
    let len = mic_samples.data.len().max(sys_resampled.len());
    let mut mixed = Vec::with_capacity(len);
    for i in 0..len {
        let m = i32::from(*mic_samples.data.get(i).unwrap_or(&0));
        let s = i32::from(*sys_resampled.get(i).unwrap_or(&0));
        let clipped = clamp_to_i16(m + s);
        mixed.push(clipped);
    }

    let file = std::io::BufWriter::new(std::fs::File::create(out_path)?);
    let mut writer = WavWriter::new(file, mic_samples.spec)?;
    for s in mixed {
        writer.write_sample(s)?;
    }
    writer.finalize()?;
    Ok(())
}

struct WavData {
    spec: WavSpec,
    data: Vec<i16>,
}

fn read_pcm_i16(path: &Path) -> Result<WavData, MixError> {
    let mut reader = crate::wav_file::open(path)?;
    let spec = reader.spec();
    if spec.bits_per_sample != 16 || spec.sample_format != SampleFormat::Int {
        return Err(MixError::UnsupportedFormat(spec));
    }
    if spec.channels != 1 {
        // Downmix stereo to mono by averaging.
        let interleaved: Vec<i16> = reader.samples::<i16>().collect::<Result<_, _>>()?;
        let mono: Vec<i16> = interleaved
            .chunks(spec.channels as usize)
            .map(|c| {
                let sum = c.iter().map(|&s| i32::from(s)).sum::<i32>();
                clamp_to_i16(sum / i32::try_from(c.len()).unwrap())
            })
            .collect();
        let mono_spec = WavSpec {
            channels: 1,
            ..spec
        };
        return Ok(WavData {
            spec: mono_spec,
            data: mono,
        });
    }
    let data: Vec<i16> = reader.samples::<i16>().collect::<Result<_, _>>()?;
    Ok(WavData { spec, data })
}

fn resample(input: &[i16], from_rate: u32, to_rate: u32) -> Result<Vec<i16>, MixError> {
    let input: Vec<f32> = input
        .iter()
        .map(|&sample| f32::from(sample) / f32::from(i16::MAX))
        .collect();
    Ok(crate::resample::resample_mono(&input, from_rate, to_rate)?
        .into_iter()
        .map(to_pcm)
        .collect())
}

fn write_test_wav(path: &Path, rate: u32, samples: &[i16]) {
    let spec = WavSpec {
        channels: 1,
        sample_rate: rate,
        bits_per_sample: 16,
        sample_format: SampleFormat::Int,
    };
    let mut w = crate::wav_file::create(path, spec).unwrap();
    for &s in samples {
        w.write_sample(s).unwrap();
    }
    w.finalize().unwrap();
}

#[test]
fn mix_passes_through_when_only_mic() {
    let dir = TempDir::new().unwrap();
    let mic = dir.path().join("mic.wav");
    let sys = dir.path().join("sys.wav");
    let out = dir.path().join("mixed.wav");
    write_test_wav(&mic, 16_000, &[100, 200, 300, 400]);
    // A previous session may have used the same path.
    write_test_wav(&sys, 16_000, &[999; 4]);
    mix(&mic, None, &out).unwrap();
    let reader = crate::wav_file::open(&out).unwrap();
    let samples: Vec<i16> = reader.into_samples::<i16>().map(|s| s.unwrap()).collect();
    assert_eq!(samples, vec![100, 200, 300, 400]);
}

#[test]
fn mix_sums_same_rate() {
    let dir = TempDir::new().unwrap();
    let mic = dir.path().join("mic.wav");
    let sys = dir.path().join("sys.wav");
    let out = dir.path().join("mixed.wav");
    write_test_wav(&mic, 16_000, &[100, 200, 300]);
    write_test_wav(&sys, 16_000, &[10, 20, 30]);
    mix(&mic, Some(&sys), &out).unwrap();
    let reader = crate::wav_file::open(&out).unwrap();
    let samples: Vec<i16> = reader.into_samples::<i16>().map(|s| s.unwrap()).collect();
    assert_eq!(samples, vec![110, 220, 330]);
}

#[test]
fn mix_clips_overflow() {
    let dir = TempDir::new().unwrap();
    let mic = dir.path().join("mic.wav");
    let sys = dir.path().join("sys.wav");
    let out = dir.path().join("mixed.wav");
    write_test_wav(&mic, 16_000, &[30_000]);
    write_test_wav(&sys, 16_000, &[30_000]);
    mix(&mic, Some(&sys), &out).unwrap();
    let reader = crate::wav_file::open(&out).unwrap();
    let samples: Vec<i16> = reader.into_samples::<i16>().map(|s| s.unwrap()).collect();
    assert_eq!(samples, vec![i16::MAX]);
}

#[test]
fn mix_resamples_different_rates() {
    let dir = TempDir::new().unwrap();
    let mic = dir.path().join("mic.wav");
    let sys = dir.path().join("sys.wav");
    let out = dir.path().join("mixed.wav");
    write_test_wav(&mic, 16_000, &vec![0; 1600]); // 100ms of silence
    write_test_wav(&sys, 48_000, &vec![100; 4800]); // 100ms at 48k
    mix(&mic, Some(&sys), &out).unwrap();
    // Output should be ~1600 samples at 16k.
    let reader = crate::wav_file::open(&out).unwrap();
    let samples_len = reader.duration() as usize;
    // Allow ±10% slack for resampler edge effects.
    assert!((1440..=1760).contains(&samples_len), "got {samples_len}");
}

fn write_wav(path: &Path, rate: u32, channels: u16, samples: &[i16]) {
    let spec = WavSpec {
        channels,
        sample_rate: rate,
        bits_per_sample: 16,
        sample_format: SampleFormat::Int,
    };
    let mut w = crate::wav_file::create(path, spec).unwrap();
    for &s in samples {
        w.write_sample(s).unwrap();
    }
    w.finalize().unwrap();
}

/// Deterministic noisy speech-like signal.
fn signal(len: usize, seed: u32) -> Vec<i16> {
    let mut state = seed.wrapping_mul(2_654_435_761).max(1);
    (0..len)
        .map(|i| {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            let tone = (i.to_f32_lossy() * 0.031).sin() * 12_000.0;
            let noise = i32::try_from(state % 4_000).unwrap() - 2_000;
            clamp_to_i16(tone.to_i32_saturating() + noise)
        })
        .collect()
}

fn read(path: &Path) -> (WavSpec, Vec<i16>) {
    let reader = crate::wav_file::open(path).unwrap();
    let spec = reader.spec();
    (spec, reader.into_samples().map(|s| s.unwrap()).collect())
}

/// The streaming mixer must reproduce the whole-file mixer exactly.
#[test]
fn streaming_mix_matches_the_whole_file_mixer() {
    let cases: &[(u32, u16, usize, u32, u16, usize)] = &[
        // mic rate, mic channels, mic frames, sys rate, sys channels, sys frames
        (16_000, 1, 4_000, 48_000, 2, 9_000),
        (16_000, 1, 1_000, 48_000, 2, 30_000),
        (44_100, 2, 20_000, 48_000, 2, 25_000),
        (48_000, 1, 7_000, 48_000, 1, 5_000),
        (16_000, 1, 300, 48_000, 1, 100),
        (16_000, 1, 0, 48_000, 2, 0),
    ];
    for (index, &(mic_rate, mic_ch, mic_frames, sys_rate, sys_ch, sys_frames)) in
        cases.iter().enumerate()
    {
        let dir = TempDir::new().unwrap();
        let mic = dir.path().join("mic.wav");
        let sys = dir.path().join("sys.wav");
        write_wav(
            &mic,
            mic_rate,
            mic_ch,
            &signal(mic_frames * mic_ch as usize, 1),
        );
        write_wav(
            &sys,
            sys_rate,
            sys_ch,
            &signal(sys_frames * sys_ch as usize, 2),
        );
        let streamed = dir.path().join("streamed.wav");
        let reference = dir.path().join("reference.wav");
        mix(&mic, Some(&sys), &streamed).unwrap();
        reference_mix(&mic, &sys, &reference).unwrap();
        let (streamed_spec, streamed) = read(&streamed);
        let (reference_spec, reference) = read(&reference);
        assert_eq!(streamed_spec, reference_spec, "case {index}");
        assert_eq!(streamed.len(), reference.len(), "case {index}");
        assert!(streamed == reference, "case {index}: samples differ");
    }
}

#[cfg(unix)]
#[test]
fn mixed_output_is_private_and_failure_leaves_no_partial_file() {
    use std::os::unix::fs::PermissionsExt;
    let dir = TempDir::new().unwrap();
    let mic = dir.path().join("mic.wav");
    let sys = dir.path().join("sys.wav");
    let out = dir.path().join("mixed.wav");
    write_wav(&mic, 16_000, 1, &signal(1_000, 3));
    write_wav(&sys, 48_000, 1, &signal(3_000, 4));
    mix(&mic, Some(&sys), &out).unwrap();
    let mode = std::fs::metadata(&out).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o600);

    // A truncated system recording fails without leaving temp files.
    let bytes = std::fs::read(&sys).unwrap();
    std::fs::write(&sys, &bytes[..bytes.len() - 1001]).unwrap();
    std::fs::remove_file(&out).unwrap();
    assert!(mix(&mic, Some(&sys), &out).is_err());
    let mut names: Vec<_> = std::fs::read_dir(dir.path())
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    assert_eq!(names, ["mic.wav", "sys.wav"]);
}
