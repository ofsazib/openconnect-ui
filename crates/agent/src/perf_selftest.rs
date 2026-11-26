//! The `make perf` self-test's busy loop (task 017), compiled only with the `perf-selftest`
//! feature, which is not a default feature: `make build` and `make bundle` pass no feature, so
//! the bundled Agent has none of this. With the feature, `OCUI_PERF_SELFTEST_BUSY=1` starts one
//! thread that spins, so `scripts/app-perf.sh` sees CPU over budget.

use std::ffi::OsStr;

/// The environment variable that turns the busy loop on.
pub const BUSY_VAR: &str = "OCUI_PERF_SELFTEST_BUSY";

/// The closed list: exactly `1` → `true`; unset and every other value → `false`.
#[must_use]
pub fn busy_requested(raw: Option<&OsStr>) -> bool {
    raw == Some(OsStr::new("1"))
}

/// Starts the spinning thread when [`BUSY_VAR`] is `1`; does nothing otherwise.
pub fn start_if_requested() {
    if !busy_requested(std::env::var_os(BUSY_VAR).as_deref()) {
        return;
    }
    let _ = std::thread::Builder::new()
        .name("perf-selftest-busy".into())
        .spawn(|| {
            loop {
                std::hint::spin_loop();
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::ffi::OsStrExt;

    #[test]
    fn busy_only_on_exactly_1() {
        assert!(busy_requested(Some(OsStr::new("1"))));
        assert!(!busy_requested(None));
        for value in ["", "0", "true", "1 ", " 1", "11", "yes", "TestOnlyValue"] {
            assert!(!busy_requested(Some(OsStr::new(value))), "{value:?}");
        }
        assert!(!busy_requested(Some(OsStr::from_bytes(&[0x31, 0xff]))));
    }
}
