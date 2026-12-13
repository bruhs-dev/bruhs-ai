//! Native file adapters for the shared, stream-based WAV codec.
use bruhs_models::logic::wav::{WavError, WavReader, WavSpec, WavWriter};
use std::fs::File;
use std::io::{BufReader, BufWriter};
use std::path::Path;

pub fn open(path: impl AsRef<Path>) -> Result<WavReader<BufReader<File>>, WavError> {
    WavReader::new(BufReader::new(File::open(path)?))
}

pub fn create(
    path: impl AsRef<Path>,
    spec: WavSpec,
) -> Result<WavWriter<BufWriter<File>>, WavError> {
    WavWriter::new(BufWriter::new(File::create(path)?), spec)
}
