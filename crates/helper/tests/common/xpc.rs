//! Task 030.01: the real Helper as a test launchd job on a unique Mach service.

use std::path::{Path, PathBuf};

use ocui_test_support::launchd::{LaunchdJob, unique_service};
use tempfile::TempDir;

/// A test job of the real Helper on `<tmp>/h.sock` and a unique Mach service, plus `extra`.
pub struct Launched {
    pub job: LaunchdJob,
    pub service: String,
    pub socket: PathBuf,
    _dir: TempDir,
}

pub fn job_with(allowed_uid: u32, extra: &[&str], run_at_load: bool) -> Launched {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("h.sock");
    let service = unique_service(ocui_core::BUNDLE_ID);
    let uid = allowed_uid.to_string();
    let mut args = vec![
        "--allowed-uid",
        uid.as_str(),
        "--socket",
        socket.to_str().unwrap(),
        "--test-mach-service",
        service.as_str(),
        "--log-level",
        "debug",
    ];
    args.extend_from_slice(extra);
    let job = LaunchdJob::start(
        ocui_core::BUNDLE_ID,
        Path::new(super::helper_bin()),
        &args,
        &service,
        run_at_load,
    );
    Launched {
        job,
        service,
        socket,
        _dir: dir,
    }
}

pub fn job(extra: &[&str]) -> Launched {
    job_with(super::my_uid(), extra, true)
}
