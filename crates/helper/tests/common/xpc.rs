//! Task 030.01: the real Helper as a test launchd job on a unique Mach service.

use std::path::Path;

use ocui_test_support::launchd::{LaunchdJob, unique_service};

/// A test job of the real Helper on a unique Mach service, plus `extra`.
pub struct Launched {
    pub job: LaunchdJob,
    pub service: String,
}

pub fn job_with(allowed_uid: u32, extra: &[&str], run_at_load: bool) -> Launched {
    let service = unique_service(ocui_core::BUNDLE_ID);
    let uid = allowed_uid.to_string();
    let mut args = vec![
        "--allowed-uid",
        uid.as_str(),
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
    Launched { job, service }
}

pub fn job(extra: &[&str]) -> Launched {
    job_with(super::my_uid(), extra, true)
}
