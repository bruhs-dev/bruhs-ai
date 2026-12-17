pub(super) use bruhs_os::state_file::{guarded_write, reject_non_file, DiskVersion, SaveError};

#[cfg(test)]
mod tests;
