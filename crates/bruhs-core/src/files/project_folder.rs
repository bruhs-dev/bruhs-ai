use std::{
    fs, io,
    path::{Path, PathBuf},
};

/// Create a project folder under the canonical user home, or return it if it already exists.
pub fn create_project_folder(path: &Path, home: &Path) -> io::Result<PathBuf> {
    if !path.is_absolute() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "An absolute folder path is required",
        ));
    }
    let home = fs::canonicalize(home)?;
    let mut ancestor = path;
    let mut missing = Vec::new();
    let mut directory = loop {
        match fs::canonicalize(ancestor) {
            Ok(directory) => break checked_directory(directory, &home)?,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                missing.push(ancestor.file_name().ok_or(error)?);
                ancestor = ancestor
                    .parent()
                    .ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))?;
            }
            Err(error) => return Err(error),
        }
    };
    for part in missing.into_iter().rev() {
        let child = directory.join(part);
        match fs::create_dir(&child) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
        }
        directory = checked_directory(fs::canonicalize(child)?, &home)?;
    }
    Ok(directory)
}

fn checked_directory(directory: PathBuf, home: &Path) -> io::Result<PathBuf> {
    if !directory.starts_with(home) {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "Path must be within your home directory",
        ));
    }
    if !fs::metadata(&directory)?.is_dir() {
        return Err(io::Error::new(
            io::ErrorKind::NotADirectory,
            "Path is not a directory",
        ));
    }
    Ok(directory)
}

#[cfg(test)]
mod tests;
