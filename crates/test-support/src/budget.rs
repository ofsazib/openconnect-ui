//! The time bounds of the kill-switch tests (task 032) and of the Helper tests' real copy check
//! (task 041), and the one way they write a fake `/bin/sh` program, so that no test wait is
//! shorter than the work it waits on and no timed call is a fake's first run.
//!
//! Every bound comes from [`PER_TEST`], the time nextest gives one test before it kills it:
//!
//! - [`PF_OPERATION`] is one kill-switch operation's budget under the Helper's `Test` config
//!   (`helper::killswitch::TEST_BUDGET`), [`ARM_WAIT`] the start task's arm wait under it
//!   (`helper::killswitch::TEST_ARM_WAIT`) and [`VERSION_RUN`] the `--version` deadline the
//!   Helper's tests give a fake openconnect (`NO_LOAD_DEADLINE`, `NO_LOAD_DEADLINE_SECS`). The
//!   helper's tests check each one equals its source. [`COPY_CHECK_RUN`] is the copy-check
//!   deadline the Helper's tests give a real copy check whose 5 s deadline they don't exercise
//!   (`NO_LOAD_COPY_CHECK`, task 041); the build fails unless
//!   `COPY_CHECK_RUN + VERSION_RUN < TEST_WAIT`.
//! - [`TEST_WAIT`] bounds each single wait in these tests and in `tunnel::tests` (a reply, a log line, a state). The
//!   longest work one wait covers is a kill-switch `Connect`: its arm, then the fake's
//!   `--version`. The build fails unless `ARM_WAIT + VERSION_RUN < TEST_WAIT < PER_TEST`, so a
//!   wait outlasts that work and still fails before nextest kills the test.
//!
//! [`write_script`] runs each script it writes once, with [`WARM_ARG`], before it returns:
//! macOS checks a new executable on its first run, which can take seconds on a loaded host.
//! Test-only: a set-up failure panics, which fails the calling test.

#![allow(
    clippy::panic,
    reason = "test fixture: a set-up failure fails the test"
)]

use std::fs;
use std::os::unix::fs::PermissionsExt as _;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// The time nextest gives one test without its own override (`.config/nextest.toml`:
/// `slow-timeout` period 30 s × `terminate-after` 4; `per_test_matches_nextest_config` parses
/// the file). The six tests in the file's `slow-timeout` overrides get 60 s × 5 (tasks 044 and
/// 049); none of them uses these bounds.
pub const PER_TEST: Duration = Duration::from_secs(120);

/// One kill-switch operation's budget under the Helper's `Test` config.
pub const PF_OPERATION: Duration = Duration::from_secs(20);

/// The start task's arm wait under the `Test` config: one queued operation ahead plus its own,
/// with 2 s margin.
pub const ARM_WAIT: Duration = Duration::from_secs(PF_OPERATION.as_secs() * 2 + 2);

/// The `--version` deadline the Helper's tests give a fake openconnect.
pub const VERSION_RUN: Duration = Duration::from_secs(60);

/// The bound of each single wait in the Helper's kill-switch and tunnel tests (`tunnel::tests` `WAIT`, task 041): [`PER_TEST`] less 10 s.
pub const TEST_WAIT: Duration = Duration::from_secs(PER_TEST.as_secs() - 10);

/// The copy-check deadline the Helper's tests give a real copy check whose deadline they don't
/// exercise: a quarter of [`PER_TEST`] (30 s).
pub const COPY_CHECK_RUN: Duration = Duration::from_secs(PER_TEST.as_secs() / 4);

const _: () = assert!(
    COPY_CHECK_RUN.as_secs() + VERSION_RUN.as_secs() < TEST_WAIT.as_secs(),
    "a copy check plus a --version run must end within one test wait"
);

const _: () = assert!(
    ARM_WAIT.as_secs() + VERSION_RUN.as_secs() < TEST_WAIT.as_secs()
        && TEST_WAIT.as_secs() < PER_TEST.as_secs(),
    "a kill-switch test wait must outlast an arm plus a --version run and end within the test"
);

/// The argument [`write_script`]'s warm run passes; a script given it exits 0 before its body.
pub const WARM_ARG: &str = "--ocui-warm";

/// A deadline [`TEST_WAIT`] from now, for a run whose deadline the test does not exercise.
#[must_use]
pub fn deadline() -> Instant {
    Instant::now() + TEST_WAIT
}

/// Polls `done` every 10 ms until it is true.
///
/// # Panics
/// Naming `what`, when `done` is still false after [`TEST_WAIT`].
pub fn wait_until(what: &str, done: impl FnMut() -> bool) {
    wait_within(TEST_WAIT, what, done);
}

/// [`wait_until`] with the bound `bound`.
fn wait_within(bound: Duration, what: &str, mut done: impl FnMut() -> bool) {
    let end = Instant::now() + bound;
    while !done() {
        assert!(Instant::now() < end, "{what} not within {bound:?}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// [`wait_until`] for an async check (the actor tests poll through `.await`).
///
/// # Panics
/// Naming `what`, when `done` is still false after [`TEST_WAIT`].
pub async fn wait_until_async(what: &str, mut done: impl AsyncFnMut() -> bool) {
    let end = Instant::now() + TEST_WAIT;
    while !done().await {
        assert!(Instant::now() < end, "{what} not within {TEST_WAIT:?}");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

/// The text [`write_script`] writes for `body`: the shebang, the warm line, then `body`.
#[must_use]
pub fn script_text(body: &str) -> String {
    format!("#!/bin/sh\n[ \"$1\" = {WARM_ARG} ] && exit 0\n{body}")
}

/// Writes `body` as an executable `/bin/sh` script at `path` ([`script_text`], mode 0755), then
/// [`warm`]s it.
///
/// # Panics
/// When the file can't be written or the warm run fails.
pub fn write_script(path: &Path, body: &str) {
    if let Err(e) = fs::write(path, script_text(body)) {
        panic!("cannot write {}: {e}", path.display());
    }
    if let Err(e) = fs::set_permissions(path, fs::Permissions::from_mode(0o755)) {
        panic!("cannot chmod {}: {e}", path.display());
    }
    warm(path);
}

/// Runs `path` once with [`WARM_ARG`] (empty environment, no stdin) and waits for it, at most
/// [`TEST_WAIT`].
///
/// # Panics
/// When it can't start, runs past [`TEST_WAIT`] (it is then killed) or exits non-zero.
pub fn warm(path: &Path) {
    let mut child = Command::new(path)
        .arg(WARM_ARG)
        .env_clear()
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap_or_else(|e| panic!("warm {}: {e}", path.display()));
    let end = Instant::now() + TEST_WAIT;
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break s,
            Ok(None) => {}
            Err(e) => panic!("warm {}: {e}", path.display()),
        }
        if Instant::now() >= end {
            let _ = child.kill();
            let _ = child.wait();
            panic!("warm {}: not within {TEST_WAIT:?}", path.display());
        }
        std::thread::sleep(Duration::from_millis(10));
    };
    assert!(status.success(), "warm {}: {status}", path.display());
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The warm run exits before the body; a later run runs it.
    #[test]
    fn write_script_warms_without_running_the_body() {
        let tmp = tempfile::tempdir().unwrap();
        let marker = tmp.path().join("ran");
        let p = tmp.path().join("s");
        write_script(&p, &format!("echo \"$1\" > '{}'\n", marker.display()));
        assert!(!marker.exists(), "the warm run ran the body");
        let mode = fs::metadata(&p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o755);
        assert_eq!(
            fs::read_to_string(&p).unwrap(),
            "#!/bin/sh\n[ \"$1\" = --ocui-warm ] && exit 0\necho \"$1\" > '".to_owned()
                + &marker.display().to_string()
                + "'\n"
        );
        let ok = Command::new(&p).arg("x").status().unwrap();
        assert!(ok.success());
        assert_eq!(fs::read_to_string(&marker).unwrap(), "x\n");
    }

    /// A missing program fails the warm run (and so the test that writes it).
    #[test]
    #[should_panic(expected = "warm")]
    fn warm_of_a_missing_program_panics() {
        let tmp = tempfile::tempdir().unwrap();
        warm(&tmp.path().join("absent"));
    }

    /// A program that exits non-zero on the warm run fails it.
    #[test]
    #[should_panic(expected = "warm")]
    fn warm_of_a_failing_program_panics() {
        let tmp = tempfile::tempdir().unwrap();
        let p = tmp.path().join("f");
        fs::write(&p, "#!/bin/sh\nexit 3\n").unwrap();
        fs::set_permissions(&p, fs::Permissions::from_mode(0o755)).unwrap();
        warm(&p);
    }

    /// The wait returns once the check holds, and panics naming `what` when it never does.
    #[test]
    fn wait_within_returns_or_names_what() {
        let mut n = 0;
        wait_within(Duration::from_secs(5), "three polls", || {
            n += 1;
            n == 3
        });
        assert_eq!(n, 3);
        let r = std::panic::catch_unwind(|| {
            wait_within(Duration::from_millis(50), "never", || false);
        });
        let msg = r.unwrap_err();
        let text = msg.downcast_ref::<String>().cloned().unwrap_or_default();
        assert!(text.starts_with("never not within"), "{text}");
    }

    /// The bounds as the module doc states them.
    #[test]
    fn bounds() {
        assert_eq!(PER_TEST, Duration::from_secs(120));
        assert_eq!(PF_OPERATION, Duration::from_secs(20));
        assert_eq!(ARM_WAIT, Duration::from_secs(42));
        assert_eq!(VERSION_RUN, Duration::from_secs(60));
        assert_eq!(TEST_WAIT, Duration::from_secs(110));
        assert_eq!(COPY_CHECK_RUN, Duration::from_secs(30));
        assert!(COPY_CHECK_RUN + VERSION_RUN < TEST_WAIT);
        assert!(ARM_WAIT + VERSION_RUN < TEST_WAIT);
        assert!(TEST_WAIT < PER_TEST);
        let d = deadline();
        assert!(d + Duration::from_secs(5) > Instant::now() + TEST_WAIT);
    }

    /// [`PER_TEST`] is the default profile's `slow-timeout` period × `terminate-after` in the
    /// workspace's `.config/nextest.toml` (the period is read as `<n>s`; any other form fails).
    #[test]
    fn per_test_matches_nextest_config() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.config/nextest.toml");
        let text = fs::read_to_string(&path).unwrap();
        let doc: toml::Table = text.parse().unwrap();
        let slow = &doc["profile"]["default"]["slow-timeout"];
        let period = slow["period"].as_str().unwrap();
        let secs: u64 = period.strip_suffix('s').unwrap().parse().unwrap();
        let times = u64::try_from(slow["terminate-after"].as_integer().unwrap()).unwrap();
        assert_eq!(Duration::from_secs(secs * times), PER_TEST);
    }

    /// The only filters a `slow-timeout` override in `.config/nextest.toml` may have (tasks 044
    /// and 049): the six script-driven tests that run past [`PER_TEST`] under `make check` or the
    /// CI coverage job.
    const SLOW_OVERRIDE_FILTERS: [&str; 6] = [
        "binary_id(agent::release_check) & test(=check_release_item_15)",
        "binary_id(agent::release_check) & test(=check_release_refuses_a_release_helper_without_a_matching_team_id)",
        "binary_id(helper::install_script) & test(=socket_dir_shapes_on_install_and_uninstall)",
        "binary_id(helper::openconnect_bundle) & test(=bundle_openconnect_dylib_cap)",
        "binary_id(agent::perf_check) & test(=perf_needs_a_gui_session)",
        "binary_id(helper::vpnc_wrapper) & test(=refused_dns_env_never_runs_vpnc_script)",
    ];

    /// The filters of the default profile's overrides that set a `slow-timeout`. Each such
    /// override must have a filter in [`SLOW_OVERRIDE_FILTERS`] and a `slow-timeout` table of
    /// exactly `period = "<n>s"` (n >= 1) and an integer `terminate-after` >= 1, so a hung test
    /// is still killed. Any other shape (the string shorthand, which never kills; a missing or
    /// zero `terminate-after`; another key; an unlisted or missing filter) is an `Err`.
    /// Overrides without a `slow-timeout` (e.g. `binary(tray_quit)`) are skipped.
    fn slow_overrides(doc: &toml::Table) -> Result<Vec<String>, String> {
        let Some(list) = doc
            .get("profile")
            .and_then(|p| p.get("default"))
            .and_then(|d| d.get("overrides"))
        else {
            return Ok(Vec::new());
        };
        let list = list.as_array().ok_or("overrides is not an array")?;
        let mut filters = Vec::new();
        for o in list {
            let o = o.as_table().ok_or("an override is not a table")?;
            let Some(slow) = o.get("slow-timeout") else {
                continue;
            };
            let filter = o
                .get("filter")
                .and_then(toml::Value::as_str)
                .ok_or("a slow-timeout override has no filter")?;
            if !SLOW_OVERRIDE_FILTERS.contains(&filter) {
                return Err(format!("unlisted slow-timeout override: {filter}"));
            }
            let slow = slow
                .as_table()
                .ok_or_else(|| format!("{filter}: slow-timeout is not a table"))?;
            if slow.len() != 2 {
                return Err(format!(
                    "{filter}: slow-timeout keys are not period and terminate-after"
                ));
            }
            let secs = slow
                .get("period")
                .and_then(toml::Value::as_str)
                .and_then(|p| p.strip_suffix('s'))
                .and_then(|n| n.parse::<u64>().ok())
                .filter(|&n| n >= 1)
                .ok_or_else(|| format!("{filter}: period is not <n>s"))?;
            let times = slow
                .get("terminate-after")
                .and_then(toml::Value::as_integer)
                .filter(|&n| n >= 1)
                .ok_or_else(|| format!("{filter}: terminate-after is not an integer >= 1"))?;
            let _ = (secs, times);
            filters.push(filter.to_owned());
        }
        Ok(filters)
    }

    /// The workspace's slow-timeout overrides are exactly the six listed tests, each once, each
    /// bounded at 60 s × 5.
    #[test]
    fn slow_overrides_are_the_six_bounded_ones() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.config/nextest.toml");
        let doc: toml::Table = fs::read_to_string(&path).unwrap().parse().unwrap();
        let mut got = slow_overrides(&doc).unwrap();
        got.sort();
        let mut want: Vec<String> = SLOW_OVERRIDE_FILTERS
            .iter()
            .map(|&f| f.to_owned())
            .collect();
        want.sort();
        assert_eq!(got, want);
        for o in doc["profile"]["default"]["overrides"].as_array().unwrap() {
            if let Some(slow) = o.get("slow-timeout") {
                assert_eq!(slow["period"].as_str(), Some("60s"));
                assert_eq!(slow["terminate-after"].as_integer(), Some(5));
            }
        }
        // The task 043.01 override is kept and has no slow-timeout.
        let tray = doc["profile"]["default"]["overrides"]
            .as_array()
            .unwrap()
            .iter()
            .find(|o| o.get("filter").and_then(toml::Value::as_str) == Some("binary(tray_quit)"))
            .unwrap();
        assert!(tray.get("slow-timeout").is_none());
    }

    /// Every shape that would leave a hung test unkilled, or widen the overrides, is refused;
    /// the bounded listed shape passes. Each doc is a construct defined here.
    #[test]
    fn slow_overrides_refuse_an_unbounded_or_unlisted_shape() {
        let listed = SLOW_OVERRIDE_FILTERS[4];
        let doc = |body: &str| -> toml::Table {
            format!("[[profile.default.overrides]]\n{body}\n")
                .parse()
                .unwrap()
        };
        let ok = doc(&format!(
            "filter = \"{listed}\"\nslow-timeout = {{ period = \"1s\", terminate-after = 1 }}"
        ));
        assert_eq!(slow_overrides(&ok), Ok(vec![listed.to_owned()]));
        let none: toml::Table = "[profile.default]\nfail-fast = false\n".parse().unwrap();
        assert_eq!(slow_overrides(&none), Ok(Vec::new()));
        let no_slow = doc("filter = \"binary(x)\"\nthreads-required = 2");
        assert_eq!(slow_overrides(&no_slow), Ok(Vec::new()));
        let bad = [
            ("string shorthand", format!("filter = \"{listed}\"\nslow-timeout = \"60s\"")),
            ("no terminate-after", format!("filter = \"{listed}\"\nslow-timeout = {{ period = \"60s\" }}")),
            ("terminate-after 0", format!("filter = \"{listed}\"\nslow-timeout = {{ period = \"60s\", terminate-after = 0 }}")),
            ("terminate-after string", format!("filter = \"{listed}\"\nslow-timeout = {{ period = \"60s\", terminate-after = \"5\" }}")),
            ("period 1m", format!("filter = \"{listed}\"\nslow-timeout = {{ period = \"1m\", terminate-after = 5 }}")),
            ("period 0s", format!("filter = \"{listed}\"\nslow-timeout = {{ period = \"0s\", terminate-after = 5 }}")),
            ("no period", format!("filter = \"{listed}\"\nslow-timeout = {{ terminate-after = 5 }}")),
            ("extra key", format!("filter = \"{listed}\"\nslow-timeout = {{ period = \"60s\", terminate-after = 5, grace-period = \"1s\" }}")),
            ("unlisted filter", "filter = \"test(=other)\"\nslow-timeout = { period = \"60s\", terminate-after = 5 }".to_owned()),
            ("widened filter", "filter = \"binary_id(agent::release_check)\"\nslow-timeout = { period = \"60s\", terminate-after = 5 }".to_owned()),
            ("no filter", "slow-timeout = { period = \"60s\", terminate-after = 5 }".to_owned()),
        ];
        for (what, body) in bad {
            assert!(slow_overrides(&doc(&body)).is_err(), "{what} passed");
        }
        let not_array: toml::Table = "[profile.default]\noverrides = 1\n".parse().unwrap();
        assert!(slow_overrides(&not_array).is_err());
    }
}
