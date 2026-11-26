//! Reading import sources from disk (Unix): a chosen file, or the `.xml` files of the Cisco
//! profile folders. Called on the Settings worker thread, never the UI thread.

use std::fs::{self, File};
use std::io::{self, Read as _};
use std::path::{Path, PathBuf};

use super::{
    CISCO_PROFILE_DIRS, ImportError, ImportReport, ImportSource, Item, MAX_DIR_FILES,
    MAX_XML_BYTES, Shown, Why, cmdline, xml,
};

fn io_err(e: &io::Error) -> ImportError {
    ImportError::Io(e.kind())
}

fn read_report(path: &Path) -> Result<ImportReport, ImportError> {
    let meta = fs::metadata(path).map_err(|e| io_err(&e))?;
    if !meta.is_file() {
        return Err(ImportError::NotRegularFile);
    }
    let max = u64::try_from(MAX_XML_BYTES).unwrap_or(u64::MAX);
    if meta.len() > max {
        return Err(ImportError::TooLarge);
    }
    let mut bytes = Vec::new();
    File::open(path)
        .map_err(|e| io_err(&e))?
        .take(max + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| io_err(&e))?;
    xml::parse_report(&bytes)
}

/// Reads one `AnyConnect` profile file: a regular file (symlinks followed) of at most
/// [`MAX_XML_BYTES`], checked by size before it is read.
///
/// # Errors
///
/// `Io`, `NotRegularFile`, `TooLarge`, or the parser's refusal.
pub fn read_xml_file(path: &Path) -> Result<ImportReport, ImportError> {
    read_report(path).map(ImportReport::finish)
}

/// The `.xml` regular files of `dir` (not symlinks, not folders; extension ASCII
/// case-insensitive), sorted by name, at most [`MAX_DIR_FILES`]; empty when `dir` can't be read.
fn xml_files(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut files: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| {
            p.extension().is_some_and(|x| x.eq_ignore_ascii_case("xml"))
                && fs::symlink_metadata(p).is_ok_and(|m| m.is_file())
        })
        .collect();
    files.sort();
    files.truncate(MAX_DIR_FILES);
    files
}

/// Reads the `.xml` files of `dirs` into one report; a refused file is one `Not imported` row
/// (its file name).
///
/// # Errors
///
/// [`ImportError::NoCiscoProfiles`] when no folder holds a readable `.xml` file.
pub fn find_cisco_in(dirs: &[&Path]) -> Result<ImportReport, ImportError> {
    let files: Vec<PathBuf> = dirs.iter().flat_map(|d| xml_files(d)).collect();
    if files.is_empty() {
        return Err(ImportError::NoCiscoProfiles);
    }
    let mut report = ImportReport::default();
    for path in files {
        match read_report(&path) {
            Ok(r) => report.merge(r),
            Err(e) => {
                let name = path
                    .file_name()
                    .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
                report.skip(Item::File(Shown::new(&name)), Why::FileRefused(e));
            }
        }
    }
    Ok(report.finish())
}

/// Reads `source`: a file, the folders of [`CISCO_PROFILE_DIRS`], or a pasted line.
///
/// # Errors
///
/// The [`ImportError`] that refuses the whole input.
pub fn read_source(source: &ImportSource) -> Result<ImportReport, ImportError> {
    match source {
        ImportSource::File(path) => read_xml_file(path),
        ImportSource::Cisco => {
            let dirs: Vec<&Path> = CISCO_PROFILE_DIRS.iter().map(Path::new).collect();
            find_cisco_in(&dirs)
        }
        ImportSource::Text(text) => cmdline::parse_command_line(text.expose()),
    }
}
