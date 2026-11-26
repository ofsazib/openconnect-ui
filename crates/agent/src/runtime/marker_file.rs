//! The cancelled-drop marker's file I/O (task 010; review r2 F1): [`load`] and [`save`] of
//! [`MARKER_FILE_NAME`] in a directory the caller passes in. The text is
//! `ocui_core::reconnect::marker`'s codec.
//!
//! The opens with POSIX flags are `platform::files`. [`load`] opens the path once, with
//! `O_NOFOLLOW | O_NONBLOCK | O_NOCTTY`, and checks only the opened handle: `fstat` must say a
//! regular file of at most [`MAX_MARKER_BYTES`], and the read goes through that handle, capped at
//! [`MAX_MARKER_BYTES`] + 1 bytes. So a symlink at the file's path is never followed (`ELOOP`), a
//! FIFO at the path doesn't block the open (`O_NONBLOCK`) and is refused by `fstat`, and
//! nothing swapped in after the open is read. Open outcomes (closed table):
//!
//! | `open` result | `load` result |
//! | --- | --- |
//! | ok, `fstat` a regular file ≤ the cap | the handle's bytes through `decode` |
//! | ok, `fstat` a regular file over the cap | `TooLarge` |
//! | ok, `fstat` any other type (directory, FIFO, device) | `NotRegularFile` |
//! | `NotFound` | `Ok(None)` |
//! | `ELOOP` (a symlink at the path) | `NotRegularFile` |
//! | any other error, the path not a regular file without following it (a socket) | `NotRegularFile` |
//! | any other error | `Io(kind)` |
//!
//! The directory itself is the caller's (`profiles::data_dir()`, the Profile store's directory)
//! and is followed like the Profile store follows it.
//!
//! [`save`] writes temp file [`MARKER_TEMP_FILE_NAME`] with `O_CREAT | O_EXCL` (which never
//! follows a symlink: a name already there fails the open), mode 0600 → fsync → rename over
//! [`MARKER_FILE_NAME`] (which replaces a symlink there, never its target) → fsync of the
//! directory, opened with `O_DIRECTORY | O_NONBLOCK` (anything but a directory fails the open
//! without blocking).

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read as _, Write as _};
use std::os::unix::fs::OpenOptionsExt as _;
use std::path::Path;

use ocui_core::reconnect::marker::{
    CancelledDrop, MARKER_FILE_NAME, MARKER_TEMP_FILE_NAME, MAX_MARKER_BYTES, MarkerError, decode,
    encode,
};

use crate::platform::files;

/// Reads the marker in `dir`: `Ok(None)` when the file is missing (outcomes in the module docs'
/// table).
///
/// # Errors
///
/// [`MarkerError::NotRegularFile`] for a symlink or a non-regular file at the path,
/// [`MarkerError::TooLarge`] for a file over the cap, an [`MarkerError::Io`] of a failed open or
/// read, and every `decode` refusal.
pub fn load(dir: &Path) -> Result<Option<CancelledDrop>, MarkerError> {
    let path = dir.join(MARKER_FILE_NAME);
    let file = match files::open_read_nofollow(&path) {
        Ok(f) => f,
        Err(e) => return open_error(&path, &e),
    };
    read_handle(file).map(Some)
}

/// The `load` result of a failed open of `path` (rows 4–7 of the module docs' table).
fn open_error(path: &Path, e: &io::Error) -> Result<Option<CancelledDrop>, MarkerError> {
    if e.kind() == io::ErrorKind::NotFound {
        return Ok(None);
    }
    if files::is_symlink_refusal(e) {
        return Err(MarkerError::NotRegularFile);
    }
    // Only names the error: nothing is opened or read here.
    match fs::symlink_metadata(path) {
        Ok(meta) if !meta.file_type().is_file() => Err(MarkerError::NotRegularFile),
        _ => Err(MarkerError::Io(e.kind())),
    }
}

/// Checks the opened `file` (`fstat`: a regular file within the cap) and decodes at most
/// [`MAX_MARKER_BYTES`] + 1 bytes read through it.
fn read_handle(file: File) -> Result<CancelledDrop, MarkerError> {
    let meta = file.metadata().map_err(|e| MarkerError::Io(e.kind()))?;
    if !meta.file_type().is_file() {
        return Err(MarkerError::NotRegularFile);
    }
    if meta.len() > MAX_MARKER_BYTES {
        return Err(MarkerError::TooLarge);
    }
    let mut bytes = Vec::new();
    file.take(MAX_MARKER_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| MarkerError::Io(e.kind()))?;
    decode(&bytes)
}

/// Writes `marked` as the marker in `dir` (temp file, fsync, rename, directory fsync; module
/// docs). A failure before the rename leaves the old file.
///
/// # Errors
///
/// [`MarkerError::Io`] of the step that failed.
pub fn save(dir: &Path, marked: CancelledDrop) -> Result<(), MarkerError> {
    let io = |e: io::Error| MarkerError::Io(e.kind());
    let temp = dir.join(MARKER_TEMP_FILE_NAME);
    match fs::remove_file(&temp) {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => return Err(io(e)),
    }
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&temp)
        .map_err(io)?;
    let written = file
        .write_all(encode(marked).as_bytes())
        .and_then(|()| file.sync_all());
    drop(file);
    if let Err(e) = written.and_then(|()| fs::rename(&temp, dir.join(MARKER_FILE_NAME))) {
        let _ = fs::remove_file(&temp);
        return Err(io(e));
    }
    sync_dir(dir).map_err(io)
}

/// Fsyncs `dir`, opened with `O_DIRECTORY | O_NONBLOCK`: anything but a directory fails the open
/// without blocking.
fn sync_dir(dir: &Path) -> io::Result<()> {
    files::open_dir_nonblock(dir).and_then(|d| d.sync_all())
}

#[cfg(test)]
#[path = "marker_file_tests.rs"]
mod tests;
