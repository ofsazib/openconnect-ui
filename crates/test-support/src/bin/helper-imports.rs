//! `helper-imports <helper binary>...` (G5, task 030.02): checks every architecture slice of each
//! file against the Helper's closed import, library, segment and section lists and for
//! kernel-entry instructions in `__TEXT,__text` and `__TEXT,__stubs`, for a shipped build
//! ([`ocui_test_support::helper_imports::file_violations`] with `Build::Shipped`).
//!
//! Exit 0: every slice of every file passes (one `helper-imports: ok <file>` line per file on
//! stdout). Exit 1: one `helper-imports: <file>: <violation>` line per violation on
//! stderr. Exit 2: usage (no file, or an argument that starts with `-`).

#![forbid(unsafe_code)]

use std::io::Write;
use std::path::Path;
use std::process::ExitCode;

use ocui_test_support::helper_imports::{Build, file_violations};

fn main() -> ExitCode {
    // argv[0] is skipped and decides nothing; the rest are the files G5 reads, as the caller.
    // nosemgrep: rust.lang.security.args.args
    let files: Vec<String> = std::env::args().skip(1).collect();
    if files.is_empty() || files.iter().any(|f| f.starts_with('-')) {
        eprintln!("usage: helper-imports <helper binary>...");
        return ExitCode::from(2);
    }
    let mut failed = false;
    for file in &files {
        let found = file_violations(Path::new(file), Build::Shipped);
        if found.is_empty() {
            let _ = writeln!(std::io::stdout(), "helper-imports: ok {file}");
        } else {
            failed = true;
            for line in found {
                eprintln!("helper-imports: {file}: {line}");
            }
        }
    }
    if failed {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}
