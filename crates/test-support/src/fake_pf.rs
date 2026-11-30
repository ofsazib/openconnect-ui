//! A temp directory standing in for the kill switch's programs (task 032): `<dir>/pfctl` and
//! `<dir>/sysctl` are symlinks to two shared `/bin/sh` scripts (under the workspace `target/`) that append each call to `<dir>/log` (`pfctl <args>` /
//! `sysctl <args>`, in order), and `<dir>/state` is where the Helper keeps its state file under
//! `--test-killswitch-dir <dir>`.
//!
//! pfctl's behaviour per command key (`E` = `-E`, `X` = `-X`, `f` = `-a … -f -`, `F` = `-a … -F
//! rules`): a `Load` saves its stdin to `<dir>/rules.last` and appends it to `<dir>/loads`;
//! a FIFO `<dir>/gate-<key>` makes the call log `stalled <key>` and block until the gate opens;
//! a file `<dir>/fail-<key>` makes it exit 1; `-E` prints `Token : <n>` (n = 101, 102, …) on
//! stderr. sysctl prints `<dir>/boot` (a fixed UUID by default). Test-only: a set-up failure
//! panics, which fails the calling test.

#![allow(
    clippy::panic,
    reason = "test fixture: a set-up failure fails the test"
)]

use std::fs;
use std::io::Write as _;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Upper bound for each wait on a kill-switch step (a safety net, not a timing assumption):
/// longer than the Helper's `Test`-config arm wait (`helper::killswitch::TEST_ARM_WAIT`, 62 s)
/// so a loaded host fails a test on the order of events, not on this bound; the helper's
/// `pf_wait_outlasts_the_test_arm_wait` test checks the relation.
pub const PF_WAIT: Duration = Duration::from_secs(75);

/// The boot id the fake sysctl prints by default.
pub const FAKE_BOOT_ID: &str = "0d4a3c4e-8b1f-4c2a-9e3d-5f6a7b8c9d0e";

/// The fake programs' directory.
#[derive(Debug)]
pub struct FakePf {
    dir: tempfile::TempDir,
}

fn write_script(path: &Path, body: &str) {
    if let Err(e) = fs::write(path, format!("#!/bin/sh\n{body}")) {
        panic!("cannot write {}: {e}", path.display());
    }
    if let Err(e) = fs::set_permissions(path, fs::Permissions::from_mode(0o755)) {
        panic!("cannot chmod {}: {e}", path.display());
    }
}

impl FakePf {
    /// A fresh directory whose `pfctl` and `sysctl` are symlinks to the shared scripts.
    ///
    /// # Panics
    /// When the set-up step fails (the calling test then fails).
    #[must_use]
    pub fn new() -> Self {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("tempdir: {e}"));
        let shared = shared_scripts();
        for name in ["pfctl", "sysctl"] {
            if let Err(e) = std::os::unix::fs::symlink(shared.join(name), dir.path().join(name)) {
                panic!("symlink {name}: {e}");
            }
        }
        let me = Self { dir };
        me.set_boot_id(FAKE_BOOT_ID);
        me
    }

    /// The directory (`--test-killswitch-dir`).
    #[must_use]
    pub fn dir(&self) -> &Path {
        self.dir.path()
    }

    /// The state file path.
    #[must_use]
    pub fn state_file(&self) -> PathBuf {
        self.dir().join("state").join("killswitch.toml")
    }

    /// The calls so far, one line each.
    #[must_use]
    pub fn log(&self) -> Vec<String> {
        fs::read_to_string(self.dir().join("log"))
            .unwrap_or_default()
            .lines()
            .map(str::to_owned)
            .collect()
    }

    /// The rule texts loaded so far, in order.
    #[must_use]
    pub fn loads(&self) -> Vec<String> {
        fs::read_to_string(self.dir().join("loads"))
            .unwrap_or_default()
            .split("----\n")
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .collect()
    }

    /// Makes `key` (`E`, `X`, `f`, `F`) exit 1 (`true`) or succeed (`false`).
    ///
    /// # Panics
    /// When the set-up step fails (the calling test then fails).
    pub fn fail(&self, key: &str, on: bool) {
        let p = self.dir().join(format!("fail-{key}"));
        if on {
            fs::write(&p, "").unwrap_or_else(|e| panic!("{e}"));
        } else {
            let _ = fs::remove_file(&p);
        }
    }

    /// Makes the next `key` call block on a gate until [`FakePf::open_gate`].
    ///
    /// # Panics
    /// When the set-up step fails (the calling test then fails).
    pub fn gate(&self, key: &str) {
        let p = self.dir().join(format!("gate-{key}"));
        let ok = std::process::Command::new("/usr/bin/mkfifo")
            .arg(&p)
            .status()
            .is_ok_and(|s| s.success());
        assert!(ok, "mkfifo {}", p.display());
    }

    /// Waits until a `key` call is blocked on its gate, then opens the gate (once).
    ///
    /// # Panics
    /// When the set-up step fails (the calling test then fails).
    pub fn open_gate(&self, key: &str) {
        self.wait_for_line(&format!("stalled {key}"));
        let p = self.dir().join(format!("gate-{key}"));
        let mut f = fs::OpenOptions::new()
            .write(true)
            .open(&p)
            .unwrap_or_else(|e| panic!("{e}"));
        let _ = f.write_all(b"\n");
        drop(f);
        let _ = fs::remove_file(&p);
    }

    /// Waits until the log holds `line` (at most [`PF_WAIT`]).
    ///
    /// # Panics
    /// When the set-up step fails (the calling test then fails).
    pub fn wait_for_line(&self, line: &str) {
        let start = Instant::now();
        while !self.log().iter().any(|l| l == line) {
            assert!(
                start.elapsed() <= PF_WAIT,
                "no `{line}` in {:?}",
                self.log()
            );
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }

    /// Sets what sysctl prints.
    ///
    /// # Panics
    /// When the set-up step fails (the calling test then fails).
    pub fn set_boot_id(&self, text: &str) {
        fs::write(self.dir().join("boot"), format!("{text}\n")).unwrap_or_else(|e| panic!("{e}"));
    }
}

/// The two scripts, written once into one directory every test process shares (a new
/// executable's first run can be slow on macOS while it is checked, so each test reuses the same
/// files). The directory is under the workspace's own `target/` (owned by the user who builds),
/// not the shared temp dir. Each script finds its test directory from `$0` (the symlink it was
/// run through).
fn shared_scripts() -> PathBuf {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target")
        .join(format!("ocui-fake-pf-{SCRIPTS_VERSION}"));
    let _ = fs::create_dir_all(&dir);
    for (name, body) in [("pfctl", PFCTL), ("sysctl", SYSCTL)] {
        let path = dir.join(name);
        if fs::read_to_string(&path).is_ok_and(|t| t == format!("#!/bin/sh\n{body}")) {
            continue;
        }
        let tmp = dir.join(format!("{name}.{}", std::process::id()));
        write_script(&tmp, body);
        if let Err(e) = fs::rename(&tmp, &path) {
            panic!("rename {}: {e}", path.display());
        }
    }
    dir
}

/// Bumped whenever a script changes.
const SCRIPTS_VERSION: u32 = 1;

const PFCTL: &str = r#"D=${0%/*}
echo "pfctl $*" >> "$D/log"
key=other
case "$1" in -E) key=E;; -X) key=X;; -a) case "$3" in -f) key=f;; -F) key=F;; esac;; esac
if [ "$key" = f ]; then /bin/cat > "$D/rules.last"; /bin/cat "$D/rules.last" >> "$D/loads"; echo '----' >> "$D/loads"; fi
if [ -p "$D/gate-$key" ]; then echo "stalled $key" >> "$D/log"; read x < "$D/gate-$key"; fi
if [ -f "$D/fail-$key" ]; then exit 1; fi
if [ "$key" = E ]; then n=$(/bin/cat "$D/token" 2>/dev/null || echo 100); n=$((n+1)); echo "$n" > "$D/token"; echo 'pf enabled' >&2; echo "Token : $n" >&2; fi
exit 0
"#;

const SYSCTL: &str = r#"D=${0%/*}
echo "sysctl $*" >> "$D/log"
/bin/cat "$D/boot"
"#;

impl Default for FakePf {
    fn default() -> Self {
        Self::new()
    }
}
