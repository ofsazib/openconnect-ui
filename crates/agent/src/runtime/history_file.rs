//! The connection history's file I/O (task 027, mirroring `marker_file`): [`load`] and [`save`]
//! of [`HISTORY_FILE_NAME`] in a directory the caller passes in. The text is
//! `ocui_core::history::codec`.
//!
//! The opens with POSIX flags are `platform::files`. [`load`] opens the path once, with
//! `O_NOFOLLOW | O_NONBLOCK | O_NOCTTY`, and checks only the opened handle: `fstat` must say a
//! regular file of at most [`MAX_FILE_BYTES`], and the read goes through that handle, capped at
//! [`MAX_FILE_BYTES`] + 1 bytes. So a symlink at the file's path is never followed (`ELOOP`), a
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
//! [`save`] writes temp file [`HISTORY_TEMP_FILE_NAME`] with `O_CREAT | O_EXCL` (which never
//! follows a symlink: a name already there fails the open; a leftover temp is removed first),
//! mode 0600 → fsync → rename over [`HISTORY_FILE_NAME`] (which replaces a symlink there, never its target) → fsync of the
//! directory, opened with `O_DIRECTORY | O_NONBLOCK` (anything but a directory fails the open
//! without blocking).

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read as _, Write as _};
use std::os::unix::fs::OpenOptionsExt as _;
use std::path::Path;

use ocui_core::history::{
    Decoded, HISTORY_FILE_NAME, HISTORY_TEMP_FILE_NAME, HistoryError, MAX_FILE_BYTES,
    SessionRecord, decode, encode,
};

use crate::platform::files;

/// Reads the history in `dir`: `Ok(None)` when the file is missing (outcomes in the module
/// docs' table).
///
/// # Errors
///
/// [`HistoryError::NotRegularFile`] for a symlink or a non-regular file at the path,
/// [`HistoryError::TooLarge`] for a file over the cap, an [`HistoryError::Io`] of a failed open or
/// read, and [`HistoryError::UnknownVersion`] from `decode`.
pub fn load(dir: &Path) -> Result<Option<Decoded>, HistoryError> {
    let path = dir.join(HISTORY_FILE_NAME);
    let file = match files::open_read_nofollow(&path) {
        Ok(f) => f,
        Err(e) => return open_error(&path, &e),
    };
    read_handle(file).map(Some)
}

/// The `load` result of a failed open of `path` (rows 4–7 of the module docs' table).
fn open_error(path: &Path, e: &io::Error) -> Result<Option<Decoded>, HistoryError> {
    if e.kind() == io::ErrorKind::NotFound {
        return Ok(None);
    }
    if files::is_symlink_refusal(e) {
        return Err(HistoryError::NotRegularFile);
    }
    // Only names the error: nothing is opened or read here.
    match fs::symlink_metadata(path) {
        Ok(meta) if !meta.file_type().is_file() => Err(HistoryError::NotRegularFile),
        _ => Err(HistoryError::Io(e.kind())),
    }
}

/// Checks the opened `file` (`fstat`: a regular file within the cap) and decodes at most
/// [`MAX_FILE_BYTES`] + 1 bytes read through it.
fn read_handle(file: File) -> Result<Decoded, HistoryError> {
    let meta = file.metadata().map_err(|e| HistoryError::Io(e.kind()))?;
    if !meta.file_type().is_file() {
        return Err(HistoryError::NotRegularFile);
    }
    if meta.len() > MAX_FILE_BYTES {
        return Err(HistoryError::TooLarge);
    }
    let mut bytes = Vec::new();
    file.take(MAX_FILE_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| HistoryError::Io(e.kind()))?;
    decode(&bytes)
}

/// Writes `records` as the history in `dir` (temp file, fsync, rename, directory fsync; module
/// docs). A failure before the rename leaves the old file.
///
/// # Errors
///
/// [`HistoryError::Io`] of the step that failed.
pub fn save(dir: &Path, records: &[SessionRecord]) -> Result<(), HistoryError> {
    let io = |e: io::Error| HistoryError::Io(e.kind());
    let temp = dir.join(HISTORY_TEMP_FILE_NAME);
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
        .write_all(encode(records).as_bytes())
        .and_then(|()| file.sync_all());
    drop(file);
    if let Err(e) = written.and_then(|()| fs::rename(&temp, dir.join(HISTORY_FILE_NAME))) {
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
#[path = "history_file_tests.rs"]
mod tests;
