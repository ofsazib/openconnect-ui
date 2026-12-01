//! Task 030.01: start-up refusals of the XPC listener, with the Helper spawned directly (not by
//! launchd): exit 1 (task 030.02: it binds no socket).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code: a failed unwrap is a failed test"
)]

mod common;

use std::process::Command;

/// T14 (D13, §13 listener creation fails → exit 1): a Mach service launchd does not offer this
/// process stops the Helper with exit 1, naming the service.
#[test]
fn unregistered_mach_service_exits_1() {
    let name = format!(
        "{}.test.unregistered.{}",
        ocui_core::BUNDLE_ID,
        std::process::id()
    );
    let out = Command::new(common::helper_bin())
        .args(["--allowed-uid", &common::my_uid().to_string()])
        .args(["--test-mach-service", &name])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(
        err.contains(&format!(
            "helper: the Mach service {name} is not available from launchd"
        )),
        "{err}"
    );
}

/// T10 (D3, §13 requirement rejected by libxpc → exit 1, fails closed): it stops before it
/// listens.
#[test]
fn invalid_test_requirement_exits_1() {
    let name = format!(
        "{}.test.badreq.{}",
        ocui_core::BUNDLE_ID,
        std::process::id()
    );
    let out = Command::new(common::helper_bin())
        .args(["--allowed-uid", &common::my_uid().to_string()])
        .args([
            "--test-mach-service",
            &name,
            "--test-peer-requirement",
            "not ((( valid",
        ])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(
        err.contains("helper: cannot use the code requirement: status 22"),
        "{err}"
    );
    assert!(!err.contains("listening"), "{err}");
}
