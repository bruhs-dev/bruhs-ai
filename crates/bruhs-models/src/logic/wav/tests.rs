use super::*;

#[test]
fn resampled_frame_counts_keep_the_capture_rounding_contract() {
    assert_eq!(resampled_len(48_000, 48_000, 16_000), 16_000);
    assert_eq!(resampled_len(16_000, 16_000, 48_000), 48_000);
    assert_eq!(resampled_len(1, 3, 2), 0);
    assert_eq!(resampled_len(0, 48_000, 16_000), 0);
}

fn u16_at(wav: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([wav[at], wav[at + 1]])
}

fn u32_at(wav: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([wav[at], wav[at + 1], wav[at + 2], wav[at + 3]])
}

#[test]
fn wav_header_is_44_bytes_and_16_bit_mono() {
    // Desktop `meetings_hub` test.
    let wav = encode_wav_16bit_mono(&[0.0, 1.0, -1.0], 16_000).unwrap();
    assert_eq!(wav.len(), 44 + 6);
    assert_eq!(&wav[0..4], b"RIFF");
    assert_eq!(u32_at(&wav, 4), 36 + 6);
    assert_eq!(&wav[8..12], b"WAVE");
    assert_eq!(&wav[12..16], b"fmt ");
    assert_eq!(u16_at(&wav, 20), 1, "PCM");
    assert_eq!(u16_at(&wav, 22), 1, "mono");
    assert_eq!(u32_at(&wav, 24), 16_000);
    assert_eq!(u32_at(&wav, 28), 32_000, "byte rate");
    assert_eq!(u16_at(&wav, 32), 2, "block align");
    assert_eq!(u16_at(&wav, 34), 16);
    assert_eq!(&wav[36..40], b"data");
    assert_eq!(u32_at(&wav, 40), 6);
}

#[test]
fn samples_are_clamped_little_endian_i16() {
    let wav = encode_wav_16bit_mono(&[0.0, 1.0, -1.0, 2.0, -2.0, 0.5, f32::NAN], 8_000).unwrap();
    let samples: Vec<i16> = wav[WAV_HEADER_LEN..]
        .as_chunks::<2>()
        .0
        .iter()
        .map(|b| i16::from_le_bytes([b[0], b[1]]))
        .collect();
    assert_eq!(
        samples,
        vec![0, 32_767, -32_767, 32_767, -32_767, 16_383, 0]
    );
}

#[test]
fn empty_input_is_a_bare_header() {
    let wav = encode_wav_16bit_mono(&[], 16_000).unwrap();
    assert_eq!(wav.len(), WAV_HEADER_LEN);
    assert_eq!(u32_at(&wav, 40), 0);
}

#[test]
fn streaming_reader_and_writer_round_trip_int16_float32_and_seek() {
    let spec = WavSpec {
        channels: 2,
        sample_rate: 48_000,
        bits_per_sample: 16,
        sample_format: SampleFormat::Int,
    };
    let mut cursor = std::io::Cursor::new(Vec::new());
    {
        let mut writer = WavWriter::new(&mut cursor, spec).unwrap();
        for s in [10i16, -10, 200, -200, 3000, -3000] {
            writer.write_sample(s).unwrap();
        }
        writer.finalize().unwrap();
    }
    let mut reader = WavReader::new(std::io::Cursor::new(cursor.into_inner())).unwrap();
    assert_eq!(reader.spec(), spec);
    assert_eq!(reader.len(), 6);
    assert_eq!(reader.duration(), 3);
    reader.seek(2).unwrap();
    let tail: Vec<i16> = reader.samples::<i16>().map(Result::unwrap).collect();
    assert_eq!(tail, vec![200, -200, 3000, -3000]);

    let fspec = WavSpec {
        channels: 1,
        sample_rate: 16_000,
        bits_per_sample: 32,
        sample_format: SampleFormat::Float,
    };
    let mut fcursor = std::io::Cursor::new(Vec::new());
    {
        let mut writer = WavWriter::new(&mut fcursor, fspec).unwrap();
        for s in [0.0f32, 0.5, -0.75] {
            writer.write_sample(s).unwrap();
        }
        writer.finalize().unwrap();
    }
    let reader = WavReader::new(std::io::Cursor::new(fcursor.into_inner())).unwrap();
    let floats: Vec<f32> = reader.into_samples::<f32>().map(Result::unwrap).collect();
    assert_eq!(floats, vec![0.0, 0.5, -0.75]);

    // Truncated data chunk must surface an error rather than ending silently.
    let mut truncated = encode_wav_16bit_mono(&[0.25, -0.25, 0.5], 16_000).unwrap();
    truncated.truncate(truncated.len() - 3);
    let reader = WavReader::new(std::io::Cursor::new(truncated)).unwrap();
    assert!(reader.into_samples::<i16>().any(|item| item.is_err()));
}

#[test]
fn malformed_stream_reports_one_error_then_ends_until_seek() {
    let mut data = encode_wav_16bit_mono(&[0.5, 0.25], 16_000).unwrap();
    data.pop();
    let mut reader = WavReader::new(std::io::Cursor::new(data)).unwrap();
    let mut samples = reader.samples::<i16>();
    assert!(samples.next().unwrap().is_ok());
    assert!(samples.next().unwrap().is_err());
    assert!(samples.next().is_none());
    reader.seek(0).unwrap();
    assert!(reader.samples::<i16>().next().unwrap().is_ok());
}

proptest::proptest! {
    #[test]
    fn wav_fuzz_truncation_and_header_edits_terminate(
        samples in proptest::collection::vec(-1.0_f32..=1.0, 0..128),
        index in 0..WAV_HEADER_LEN,
        value in proptest::prelude::any::<u8>(),
        cut in 0_usize..32,
    ) {
        let mut data = encode_wav_16bit_mono(&samples, 16_000).unwrap();
        data[index] = value;
        data.truncate(data.len().saturating_sub(cut));
        if let Ok(reader) = WavReader::new(data.as_slice()) {
            let mut stream = reader.into_samples::<i16>();
            let mut count = 0;
            while let Some(item) = stream.next() {
                count += 1;
                proptest::prop_assert!(count <= data.len() + 1);
                if item.is_err() {
                    proptest::prop_assert!(stream.next().is_none());
                    break;
                }
            }
        }
    }
}

#[test]
fn extended_format_header_is_read_in_bounded_chunks() {
    struct Bounded<'a>(&'a [u8]);
    impl Read for Bounded<'_> {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            assert!(buf.len() <= 8192, "oversized read of {} bytes", buf.len());
            self.0.read(buf)
        }
    }
    let mut data = encode_wav_16bit_mono(&[0.0], 16_000).unwrap();
    data[16..20].copy_from_slice(&65_537_u32.to_le_bytes());
    data.splice(36..36, std::iter::repeat_n(0, 65_537 - 16 + 1));
    let mut reader = WavReader::new(Bounded(&data)).unwrap();
    assert_eq!(reader.samples::<i16>().next().unwrap().unwrap(), 0);
}
