//! G5 on the shipped build (task 030.02 fix round 3, review r2 finding 1): the `helper-imports`
//! check that `scripts/helper-imports.sh` runs in `make check` and `make bundle`, fed the release
//! builds of `tests/fixtures/g5-shapes` for both architectures, built the way the gate builds the
//! Helper (`cargo build --release --locked` for `aarch64-apple-darwin` and `x86_64-apple-darwin`).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code: a failed unwrap is a failed test"
)]

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const TRIPLES: [(&str, &str); 2] = [
    ("aarch64-apple-darwin", "arm64"),
    ("x86_64-apple-darwin", "x86_64"),
];

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap()
}

/// Builds the fixture in the release profile for both triples into `target/g5-fixture` and
/// returns that dir. The environment is cleared (only `PATH`, `HOME` and `TMPDIR` kept), so the
/// coverage flags `cargo llvm-cov` sets for `make test` do not reach it, as they do not reach
/// `make check`'s or `make bundle`'s release build.
fn build_fixture() -> PathBuf {
    let target = repo().join("target/g5-fixture");
    let cargo = Path::new(env!("CARGO"));
    let mut cmd = Command::new(cargo);
    cmd.env_clear();
    for var in ["PATH", "HOME", "TMPDIR"] {
        if let Some(v) = std::env::var_os(var) {
            cmd.env(var, v);
        }
    }
    cmd.env("RUSTC", cargo.with_file_name("rustc"))
        .current_dir(repo().join("crates/test-support/tests/fixtures/g5-shapes"))
        .args([
            "build",
            "--release",
            "--locked",
            "--offline",
            "--target-dir",
        ])
        .arg(&target);
    for (triple, _) in TRIPLES {
        cmd.args(["--target", triple]);
    }
    let out = cmd.output().unwrap();
    assert!(
        out.status.success(),
        "fixture build: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    target
}

/// The release slice of fixture `bin` for `triple`.
fn slice(target: &Path, triple: &str, bin: &str) -> PathBuf {
    target.join(triple).join("release").join(bin)
}

/// `lipo -create` of both slices of `bin` into `dir` (as `packaging/bundle.sh` joins the Helper).
fn universal(target: &Path, bin: &str, dir: &Path) -> PathBuf {
    let out = dir.join(bin);
    let status = Command::new("/usr/bin/lipo")
        .arg("-create")
        .arg("-output")
        .arg(&out)
        .args(TRIPLES.map(|(triple, _)| slice(target, triple, bin)))
        .status()
        .unwrap();
    assert!(status.success());
    out
}

fn check(files: &[&Path]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_helper-imports"))
        .args(files)
        .output()
        .unwrap()
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

/// G5 red rows (review r2 finding 1): a listener the debug or coverage-instrumented test-run
/// build does not compile in is refused in every slice that holds it, in the universal file and
/// in the two per-triple slices the gate checks; a slice without it has no violation line.
#[test]
fn build_only_listeners_are_refused_in_each_slice() {
    let target = build_fixture();
    let dir = tempfile::tempdir().unwrap();
    // (fixture binary, the architectures whose slice holds the listener)
    let rows: &[(&str, &[&str])] = &[
        ("release_only", &["arm64", "x86_64"]),
        ("not_coverage", &["arm64", "x86_64"]),
        ("x86_64_only", &["x86_64"]),
    ];
    for (bin, archs) in rows {
        let fat = universal(&target, bin, dir.path());
        let thin = TRIPLES.map(|(triple, _)| slice(&target, triple, bin));
        let inputs: [(Vec<&Path>, [&Path; 2]); 2] = [
            (vec![fat.as_path()], [fat.as_path(), fat.as_path()]),
            (
                vec![thin[0].as_path(), thin[1].as_path()],
                [thin[0].as_path(), thin[1].as_path()],
            ),
        ];
        for (files, per_arch) in inputs {
            let out = check(&files);
            let err = text(&out.stderr);
            assert_eq!(out.status.code(), Some(1), "{bin}: {err}");
            for ((_, arch), file) in TRIPLES.iter().zip(per_arch) {
                let prefix = format!("helper-imports: {}: {arch}: ", file.display());
                if archs.contains(arch) {
                    for symbol in ["_socket", "_bind", "_listen"] {
                        let line = format!("{prefix}import {symbol} outside the allow-list");
                        assert!(
                            err.lines().any(|l| l == line),
                            "{bin}: {line} missing: {err}"
                        );
                    }
                } else {
                    assert!(
                        !err.lines().any(|l| l.starts_with(&prefix)),
                        "{bin} {arch}: {err}"
                    );
                }
            }
        }
    }
}

/// G5's command line and its default branch: usage exits 2; a passing file prints its ok line; a
/// slice without the Helper's identity import, a file `lipo` cannot read and a slice of an
/// architecture off the list (arm64e, and a CPU type defined here) each exit 1 with their line.
#[test]
fn helper_imports_cli_rows() {
    for args in [&[][..], &["-x"], &["--"], &["--release"]] {
        let out = Command::new(env!("CARGO_BIN_EXE_helper-imports"))
            .args(args)
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(2), "{args:?}");
        assert_eq!(
            text(&out.stderr),
            "usage: helper-imports <helper binary>...\n"
        );
    }

    let target = build_fixture();
    let dir = tempfile::tempdir().unwrap();
    let clean = universal(&target, "clean", dir.path());
    let out = check(&[&clean]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert_eq!(
        text(&out.stdout),
        format!("helper-imports: ok {}\n", clean.display())
    );

    let anonymous = universal(&target, "no_identity", dir.path());
    let missing = dir.path().join("missing");
    let not_macho = dir.path().join("not-macho");
    std::fs::write(&not_macho, b"#!/bin/sh\nexit 0\n").unwrap();
    let arm64e = dir.path().join("arm64e");
    let unknown_cpu = dir.path().join("unknown-cpu");
    let mut bytes = std::fs::read(slice(&target, "aarch64-apple-darwin", "clean")).unwrap();
    bytes[8..12].copy_from_slice(&2u32.to_le_bytes()); // CPU_SUBTYPE_ARM64E
    std::fs::write(&arm64e, &bytes).unwrap();
    bytes[4..8].copy_from_slice(&0x0100_007f_u32.to_le_bytes()); // a CPU type defined here
    bytes[8..12].copy_from_slice(&0u32.to_le_bytes());
    std::fs::write(&unknown_cpu, &bytes).unwrap();

    let rows: Vec<(&Path, Vec<String>)> = vec![
        (
            &anonymous,
            ["arm64", "x86_64"]
                .map(|a| {
                    format!("{a}: not the Helper (no _xpc_connection_create_mach_service import)")
                })
                .to_vec(),
        ),
        (&missing, vec!["/usr/bin/lipo failed: ".to_owned()]),
        (&not_macho, vec!["/usr/bin/lipo failed: ".to_owned()]),
        (
            &arm64e,
            vec!["arm64e: architecture outside the list (arm64, x86_64)".to_owned()],
        ),
        (
            &unknown_cpu,
            vec!["unknown(16777343,0): architecture outside the list (arm64, x86_64)".to_owned()],
        ),
    ];
    for (file, wants) in rows {
        // With the passing file first: its ok line, the failing file's lines, exit 1.
        let out = check(&[&clean, file]);
        let err = text(&out.stderr);
        assert_eq!(out.status.code(), Some(1), "{}: {err}", file.display());
        assert_eq!(
            text(&out.stdout),
            format!("helper-imports: ok {}\n", clean.display())
        );
        let prefix = format!("helper-imports: {}: ", file.display());
        assert!(
            err.lines().all(|l| l.starts_with(&prefix)),
            "{}: {err}",
            file.display()
        );
        for want in wants {
            let line = format!("{prefix}{want}");
            assert!(
                err.lines().any(|l| l.starts_with(&line)),
                "{line} missing: {err}"
            );
        }
    }
}

/// `make -n` with make's own state variables removed (a child make inherits the parent's flags).
fn make_n(target: &str) -> String {
    let mut make = Command::new("make");
    make.current_dir(repo()).args(["-n", target]);
    for var in ["MAKEFLAGS", "MFLAGS", "MAKELEVEL"] {
        make.env_remove(var);
    }
    let out = make.output().unwrap();
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    text(&out.stdout)
}

/// G5's wiring: `make helper-imports` runs the script (build and check); `make check` lists the
/// `helper-imports` step; `make bundle` checks the slices it built (`--no-build`) after its cargo
/// build and before `packaging/bundle.sh` joins them.
#[test]
fn make_runs_the_shipped_build_check_in_check_and_bundle() {
    let lines = make_n("helper-imports");
    assert!(
        lines.lines().any(|l| l == "bash scripts/helper-imports.sh"),
        "{lines}"
    );

    let check = make_n("check");
    assert!(
        check.split_whitespace().any(|w| w == "helper-imports")
            || check.lines().any(|l| l == "bash scripts/helper-imports.sh"),
        "{check}"
    );

    let bundle = make_n("bundle");
    let at = |want: &dyn Fn(&str) -> bool| {
        bundle
            .lines()
            .position(want)
            .unwrap_or_else(|| panic!("{bundle}"))
    };
    let build = at(&|l| l.starts_with("cargo build --release"));
    let g5 = at(&|l| l == "bash scripts/helper-imports.sh --no-build");
    let join = at(&|l| l == "bash packaging/bundle.sh");
    assert!(build < g5 && g5 < join, "{bundle}");
}

/// The script's usage: any argument other than `--no-build`, or more than one, exits 2 before
/// cargo runs.
#[test]
fn helper_imports_script_usage() {
    for args in [&["--build"][..], &["--no-build", "x"], &["x"]] {
        let out = Command::new("/bin/bash")
            .arg(repo().join("scripts/helper-imports.sh"))
            .args(args)
            .env("PATH", "/usr/bin:/bin")
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(2), "{args:?}");
        assert_eq!(
            text(&out.stderr),
            "usage: bash scripts/helper-imports.sh [--no-build]\n",
            "{args:?}"
        );
    }
}
