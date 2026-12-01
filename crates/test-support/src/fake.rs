//! A temp directory holding the `fake-openconnect` binary at `<tmp>/copy/bin/openconnect` (the
//! layout of the root-owned openconnect copy, task 031), its modes and what it recorded (task
//! 006). See `src/bin/fake-openconnect.rs` for the modes.
//! Test-only: a set-up failure panics, which fails the calling test.

#![allow(
    clippy::panic,
    reason = "test fixture: a set-up failure fails the test"
)]

use std::ffi::{OsStr, OsString};
use std::fs;
use std::os::unix::ffi::OsStringExt;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// The fake's source file: a built fake older than it is stale.
pub const FAKE_SOURCE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/src/bin/fake-openconnect.rs");

/// Upper bound for each wait on the fake (a safety net, not a timing assumption).
pub const FAKE_WAIT: Duration = Duration::from_secs(10);

/// Checks that `bin` exists and is not older than `source`.
///
/// # Errors
/// The message the test fails with.
pub fn check_fake(bin: &Path, source: &Path) -> Result<(), String> {
    let Ok(meta) = fs::metadata(bin) else {
        return Err(format!(
            "fake-openconnect missing at {}: run the tests with --workspace",
            bin.display()
        ));
    };
    let built = meta.modified().map_err(|e| e.to_string())?;
    let written = fs::metadata(source)
        .and_then(|m| m.modified())
        .map_err(|e| e.to_string())?;
    if built < written {
        return Err(format!(
            "fake-openconnect at {} is older than its source: rebuild with --workspace",
            bin.display()
        ));
    }
    Ok(())
}

/// The built `fake-openconnect` in the cargo profile directory (`target/<profile>/`) that holds
/// the running test binary: the nearest ancestor of `current_exe()` with that file.
///
/// # Panics
/// When none is found, or it is stale ([`check_fake`]).
#[must_use]
pub fn fake_bin() -> PathBuf {
    // Finds the cargo profile dir of the running test binary (test-only), not a security decision.
    // nosemgrep: rust.lang.security.current-exe.current-exe
    let exe = std::env::current_exe().unwrap_or_default();
    let found = exe
        .ancestors()
        .skip(1)
        .map(|dir| dir.join("fake-openconnect"))
        .find(|p| p.is_file());
    let bin = found.unwrap_or_else(|| exe.with_file_name("fake-openconnect"));
    if let Err(msg) = check_fake(&bin, Path::new(FAKE_SOURCE)) {
        panic!("{msg}");
    }
    bin
}

/// What one run of the fake recorded.
#[derive(Debug, Clone, Default)]
pub struct Record {
    /// Its pid.
    pub pid: u32,
    /// The program path it ran as.
    pub exe: PathBuf,
    /// Its arguments (without the program name).
    pub argv: Vec<OsString>,
    /// Its whole environment, `k=v`; [`Record::env_without_coverage`] drops the coverage runtime's own variables.
    pub env: Vec<OsString>,
    /// Every byte it read on stdin so far (at least the first line at `ready`; later reads are
    /// added; the record `stdin-eof` marks EOF; task 018).
    pub stdin: Vec<u8>,
    /// The signals it caught, one name per line.
    pub signals: String,
}

/// The name prefixes of the coverage runtime's own variables (`__LLVM_PROFILE_RT_INIT_ONCE`,
/// `LLVM_PROFILE_FILE`), the only ones [`Record::env_without_coverage`] drops.
const COVERAGE_ENV_PREFIXES: [&[u8]; 2] = [b"__LLVM_PROFILE", b"LLVM_PROFILE"];

/// Whether the recorded `k=v` `entry` is a coverage runtime variable: its name (the bytes before
/// the first `=`) starts with one of [`COVERAGE_ENV_PREFIXES`], compared byte-wise and
/// case-sensitively. An entry with no `=` is not one.
fn is_coverage_var(entry: &OsStr) -> bool {
    let bytes = entry.as_encoded_bytes();
    let Some(eq) = bytes.iter().position(|b| *b == b'=') else {
        return false;
    };
    let name = &bytes[..eq];
    COVERAGE_ENV_PREFIXES.iter().any(|p| name.starts_with(p))
}

impl Record {
    /// [`Record::env`] without the coverage runtime's variables (names starting with
    /// `__LLVM_PROFILE` or `LLVM_PROFILE`), in recorded order; every other entry, including one
    /// with no `=`, is kept. Known limit: a leaked variable with such a name is hidden here (it
    /// stays in [`Record::env`]).
    #[must_use]
    pub fn env_without_coverage(&self) -> Vec<OsString> {
        self.env
            .iter()
            .filter(|e| !is_coverage_var(e))
            .cloned()
            .collect()
    }
}

/// The temp directory.
pub struct FakeDir {
    tmp: tempfile::TempDir,
}

fn split_nul(bytes: &[u8]) -> Vec<OsString> {
    if bytes.is_empty() {
        return Vec::new();
    }
    bytes
        .split(|b| *b == 0)
        .map(|s| OsString::from_vec(s.to_vec()))
        .collect()
}

impl FakeDir {
    /// `<tmp>/copy/`: the layout of the root-owned openconnect copy (task 031), owned by the
    /// test user (files with the user's egid as group): `bin/openconnect` (the fake, 0755),
    /// `etc/gnutls-config` (task 031.02, 0644), `etc/vpnc-script` and `etc/vpnc-wrapper` (task
    /// 025, 0755), an empty `lib/`, every directory 0755, and `manifest.sha256` (0644) listing
    /// the four files with their SHA-256.
    /// The modes go in `<tmp>/mode`.
    ///
    /// # Panics
    /// When the temp directory can't be set up.
    #[must_use]
    pub fn new(modes: &[&str]) -> Self {
        let tmp = tempfile::tempdir().unwrap_or_else(|e| panic!("tempdir: {e}"));
        let fake = Self { tmp };
        let dir = fake.pins();
        let setup = || -> std::io::Result<()> {
            for d in [&dir, &dir.join("bin"), &dir.join("etc"), &dir.join("lib")] {
                fs::create_dir(d)?;
                fs::set_permissions(d, fs::Permissions::from_mode(0o755))?;
            }
            fs::copy(fake_bin(), dir.join("bin/openconnect"))?;
            Self::own(&dir.join("bin/openconnect"), 0o755);
            fake.plant("etc/gnutls-config", b"# priority file\n", 0o644);
            fake.plant("etc/vpnc-script", b"#!/bin/sh\nexit 0\n", 0o755);
            fake.plant("etc/vpnc-wrapper", b"#!/bin/sh\nexit 0\n", 0o755);
            fake.rewrite_manifest();
            fake.set_modes(modes);
            fs::create_dir(fake.root().join("records"))
        };
        setup().unwrap_or_else(|e| panic!("fake setup: {e}"));
        fake
    }

    /// `<tmp>`.
    #[must_use]
    pub fn root(&self) -> &Path {
        self.tmp.path()
    }

    /// `<tmp>/copy`: the copy root to check (`--test-openconnect-dir`).
    #[must_use]
    pub fn pins(&self) -> PathBuf {
        self.root().join("copy")
    }

    /// `<tmp>/copy/bin/openconnect`.
    #[must_use]
    pub fn openconnect(&self) -> PathBuf {
        self.pins().join("bin").join("openconnect")
    }

    /// `<tmp>/copy/manifest.sha256`.
    #[must_use]
    pub fn manifest(&self) -> PathBuf {
        self.pins().join("manifest.sha256")
    }

    /// Sets `path`'s mode and its group to the test process's egid (a file created in a
    /// directory takes that directory's group on macOS).
    fn own(path: &Path, mode: u32) {
        let egid = nix::unistd::getegid().as_raw();
        std::os::unix::fs::chown(path, None, Some(egid))
            .and_then(|()| fs::set_permissions(path, fs::Permissions::from_mode(mode)))
            .unwrap_or_else(|e| panic!("own {}: {e}", path.display()));
    }

    /// Writes `bytes` to `<copy>/<rel>` (replacing a file there) with `mode` and the egid as
    /// group. The manifest is left as it is ([`FakeDir::rewrite_manifest`] lists it).
    ///
    /// # Panics
    /// When the file can't be written.
    pub fn plant(&self, rel: &str, bytes: &[u8], mode: u32) {
        let path = self.pins().join(rel);
        let _ = fs::remove_file(&path);
        fs::write(&path, bytes).unwrap_or_else(|e| panic!("plant {rel}: {e}"));
        Self::own(&path, mode);
    }

    /// Flips the low bit of the last byte of `<copy>/<rel>` in place (same inode, mode and
    /// owner), so its SHA-256 no longer matches the manifest.
    ///
    /// # Panics
    /// When the file can't be read or written.
    pub fn flip_byte(&self, rel: &str) {
        use std::io::{Seek, SeekFrom, Write};
        let path = self.pins().join(rel);
        let mut bytes = fs::read(&path).unwrap_or_else(|e| panic!("read {rel}: {e}"));
        let last = bytes
            .len()
            .checked_sub(1)
            .unwrap_or_else(|| panic!("{rel} is empty"));
        bytes[last] ^= 1;
        let mut f = fs::OpenOptions::new()
            .write(true)
            .open(&path)
            .unwrap_or_else(|e| panic!("open {rel}: {e}"));
        f.seek(SeekFrom::Start(last as u64))
            .and_then(|_| f.write_all(&bytes[last..]))
            .unwrap_or_else(|e| panic!("write {rel}: {e}"));
    }

    /// Rewrites `manifest.sha256` (0644, egid group) to list every regular file now in `bin/`,
    /// `etc/` and `lib/`, sorted by path, with its SHA-256 (`<hex>  <rel>` lines).
    ///
    /// # Panics
    /// When a file can't be read or the manifest written.
    pub fn rewrite_manifest(&self) {
        use sha2::Digest;
        use std::fmt::Write as _;
        let mut rels = Vec::new();
        for d in ["bin", "etc", "lib"] {
            let rd = fs::read_dir(self.pins().join(d)).unwrap_or_else(|e| panic!("{d}: {e}"));
            for e in rd.filter_map(Result::ok) {
                if e.file_type().is_ok_and(|t| t.is_file()) {
                    rels.push(format!("{d}/{}", e.file_name().to_string_lossy()));
                }
            }
        }
        rels.sort();
        let mut text = String::new();
        for rel in rels {
            let bytes = fs::read(self.pins().join(&rel)).unwrap_or_else(|e| panic!("{rel}: {e}"));
            for b in sha2::Sha256::digest(&bytes) {
                let _ = write!(text, "{b:02x}");
            }
            text.push_str("  ");
            text.push_str(&rel);
            text.push('\n');
        }
        self.plant("manifest.sha256", text.as_bytes(), 0o644);
    }

    /// Replaces the modes (`<tmp>/mode`, one per line); the fake reads them at each start, so a
    /// run started after this call uses them (task 041: one `FakeDir` for many runs).
    ///
    /// # Panics
    /// When the file can't be written.
    pub fn set_modes(&self, modes: &[&str]) {
        fs::write(self.root().join("mode"), modes.join("\n"))
            .unwrap_or_else(|e| panic!("mode: {e}"));
    }

    /// Releases a `version-gate` fake.
    ///
    /// # Panics
    /// When the gate file can't be written.
    pub fn open_gate(&self) {
        fs::write(self.root().join("gate"), b"").unwrap_or_else(|e| panic!("gate: {e}"));
    }

    /// Sets what an `output` / `output-gate` fake prints: `stdout` first, then `stderr`.
    ///
    /// # Panics
    /// When the files can't be written.
    pub fn set_output(&self, stdout: &[u8], stderr: &[u8]) {
        fs::write(self.root().join("out-stdout"), stdout).unwrap_or_else(|e| panic!("out: {e}"));
        fs::write(self.root().join("out-stderr"), stderr).unwrap_or_else(|e| panic!("err: {e}"));
    }

    /// Sets the prompts a `prompt` fake prints, in order (task 018).
    ///
    /// # Panics
    /// When the files can't be written.
    pub fn set_prompts(&self, prompts: &[&[u8]]) {
        for (i, p) in prompts.iter().enumerate() {
            fs::write(self.root().join(format!("prompt-{}", i + 1)), p)
                .unwrap_or_else(|e| panic!("prompt: {e}"));
        }
    }

    /// Lets a `prompt` fake go on past prompt `i` without an answer (`0`: releases
    /// `prompt-gate`; task 018).
    ///
    /// # Panics
    /// When the file can't be written.
    pub fn prompt_go(&self, i: usize) {
        fs::write(self.root().join(format!("prompt-go-{i}")), b"")
            .unwrap_or_else(|e| panic!("prompt go: {e}"));
    }

    /// Releases an `output-gate` fake.
    ///
    /// # Panics
    /// When the gate file can't be written.
    pub fn open_output_gate(&self) {
        fs::write(self.root().join("output-gate"), b"")
            .unwrap_or_else(|e| panic!("output gate: {e}"));
    }

    /// The pid of the `/bin/sleep` an `orphan` run `pid` started, once recorded.
    #[must_use]
    pub fn orphan_pid(&self, pid: u32) -> Option<u32> {
        fs::read_to_string(self.records_dir().join(pid.to_string()).join("orphan"))
            .ok()
            .and_then(|s| s.parse().ok())
    }

    fn records_dir(&self) -> PathBuf {
        self.root().join("records")
    }

    /// How many times the fake ran with `--version`.
    #[must_use]
    pub fn version_runs(&self) -> usize {
        self.entries()
            .iter()
            .filter(|n| {
                n.starts_with("version-") && Path::new(n).extension().is_none_or(|e| e != "part")
            })
            .count()
    }

    fn entries(&self) -> Vec<String> {
        fs::read_dir(self.records_dir()).map_or_else(
            |_| Vec::new(),
            |rd| {
                rd.filter_map(Result::ok)
                    .map(|e| e.file_name().to_string_lossy().into_owned())
                    .collect()
            },
        )
    }

    /// The pids of every non-`--version` run, sorted.
    #[must_use]
    pub fn spawned(&self) -> Vec<u32> {
        let mut v: Vec<u32> = self
            .entries()
            .iter()
            .filter_map(|n| n.parse().ok())
            .collect();
        v.sort_unstable();
        v
    }

    /// Whether `records/<pid>/<name>` exists.
    #[must_use]
    pub fn has(&self, pid: u32, name: &str) -> bool {
        self.records_dir().join(pid.to_string()).join(name).exists()
    }

    /// What run `pid` recorded so far.
    #[must_use]
    pub fn record(&self, pid: u32) -> Record {
        let dir = self.records_dir().join(pid.to_string());
        let read = |n: &str| fs::read(dir.join(n)).unwrap_or_default();
        Record {
            pid,
            exe: PathBuf::from(OsString::from_vec(read("exe"))),
            argv: split_nul(&read("argv")),
            env: split_nul(&read("env")),
            stdin: read("stdin"),
            signals: String::from_utf8_lossy(&read("signals")).into_owned(),
        }
    }

    /// Every byte under `records/` (to search for a planted secret's absence outside `stdin`).
    #[must_use]
    pub fn all_recorded_except_stdin(&self) -> Vec<u8> {
        let mut out = Vec::new();
        for pid in self.spawned() {
            let r = self.record(pid);
            out.extend(r.exe.as_os_str().as_encoded_bytes());
            for a in r.argv.iter().chain(&r.env) {
                out.extend(a.as_encoded_bytes());
                out.push(b' ');
            }
            out.extend(r.signals.as_bytes());
        }
        out
    }

    /// Blocks until the only spawned run has written `ready` (or `name`), returning its pid.
    ///
    /// # Panics
    /// After [`FAKE_WAIT`].
    #[must_use]
    pub fn wait_for(&self, name: &str) -> u32 {
        let end = Instant::now() + FAKE_WAIT;
        loop {
            if let Some(&pid) = self.spawned().last()
                && self.has(pid, name)
            {
                return pid;
            }
            assert!(Instant::now() < end, "the fake never wrote {name}");
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PATH: &str = "PATH=/usr/bin:/bin:/usr/sbin:/sbin";

    fn rec(env: &[&[u8]]) -> Record {
        Record {
            env: env.iter().map(|e| OsString::from_vec(e.to_vec())).collect(),
            ..Record::default()
        }
    }

    /// T03, T04 (AC2, §8, §13-3, §13-4): only `__LLVM_PROFILE*` / `LLVM_PROFILE*` names are
    /// dropped; any other extra entry is kept, so the exact-env assertion fails.
    #[test]
    fn env_without_coverage_drops_only_coverage_names() {
        let path = [OsString::from(PATH)];
        let dropped: &[&[u8]] = &[
            b"__LLVM_PROFILE_RT_INIT_ONCE=__LLVM_PROFILE_RT_INIT_ONCE",
            b"LLVM_PROFILE_FILE=/tmp/x.profraw",
            b"LLVM_PROFILE=1",
            b"__LLVM_PROFILE=1",
            b"LLVM_PROFILE_FILE=",
        ];
        assert_eq!(rec(&[PATH.as_bytes()]).env_without_coverage(), path);
        for extra in dropped {
            let r = rec(&[PATH.as_bytes(), extra]);
            assert_eq!(r.env_without_coverage(), path, "{extra:?}");
            assert_eq!(r.env.len(), 2, "raw env keeps {extra:?}");
        }
        let kept: &[&[u8]] = &[
            b"HOME=/x",
            b"OCUI_SECRET=s3cr3t",
            b"XLLVM_PROFILE_FILE=x",
            b"_LLVM_PROFILE_FILE=x",
            b"llvm_profile_file=x",
            b"LLVM_PROFIL=x",
            b"TEST_ONLY_LLVM_PROFILE_X=1",
            b"FOO=LLVM_PROFILE_FILE",
            b"=LLVM_PROFILE_FILE",
            b"LLVM_PROFILE_FILE",
            b"\xffLLVM_PROFILE=x",
        ];
        for extra in kept {
            let got = rec(&[PATH.as_bytes(), extra]).env_without_coverage();
            assert_ne!(got, path, "{extra:?} must fail the exact-env assertion");
            assert_eq!(
                got,
                [OsString::from(PATH), OsString::from_vec(extra.to_vec())],
                "{extra:?}"
            );
        }
        assert_eq!(
            rec(&[b"A=1", b"LLVM_PROFILE_FILE=x", b"B=2"]).env_without_coverage(),
            [OsString::from("A=1"), OsString::from("B=2")]
        );
    }

    /// T58: a missing or stale fake fails with its message.
    #[test]
    fn check_fake_fails_closed() {
        let tmp = tempfile::tempdir().unwrap();
        let bin = tmp.path().join("fake-openconnect");
        let src = tmp.path().join("fake.rs");
        fs::write(&src, b"src").unwrap();
        let missing = check_fake(&bin, &src).unwrap_err();
        assert_eq!(
            missing,
            format!(
                "fake-openconnect missing at {}: run the tests with --workspace",
                bin.display()
            )
        );
        fs::write(&bin, b"bin").unwrap();
        let old = std::time::SystemTime::now() - Duration::from_secs(3600);
        fs::File::options()
            .write(true)
            .open(&bin)
            .unwrap()
            .set_modified(old)
            .unwrap();
        let stale = check_fake(&bin, &src).unwrap_err();
        assert_eq!(
            stale,
            format!(
                "fake-openconnect at {} is older than its source: rebuild with --workspace",
                bin.display()
            )
        );
        fs::File::options()
            .write(true)
            .open(&bin)
            .unwrap()
            .set_modified(std::time::SystemTime::now() + Duration::from_secs(60))
            .unwrap();
        assert_eq!(check_fake(&bin, &src), Ok(()));
    }
}
