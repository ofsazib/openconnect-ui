//! Packaging fixtures shared by `bundle_check.rs` (task 017) and `release_check.rs` (task 028):
//! tiny Mach-O programs compiled with `cc`, fake app bundles built from them, stub tools written
//! into a temp dir put first on `PATH`, and a read-only DMG mount that detaches on drop.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Mutex, OnceLock};

/// The bundle id the fixtures carry: the workspace's (`[workspace.metadata.app] bundle-id`).
pub const ID: &str = ocui_core::BUNDLE_ID;
/// The version the fixtures carry: the workspace version, what `packaging/app-meta.sh` prints.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// The repo root.
pub fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Runs `cmd args`, asserting it succeeds.
pub fn sh(cmd: &str, args: &[&str]) {
    let out = Command::new(cmd).args(args).output().unwrap();
    assert!(
        out.status.success(),
        "{cmd} {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

/// A Mach-O kind the fixtures compile (closed list).
#[derive(Clone, Copy)]
pub enum Macho {
    /// `x86_64` + `arm64`, minos 13.0: what `make bundle` makes.
    Universal13,
    /// `x86_64` + `arm64`, minos 14.0.
    Universal14,
    /// `x86_64` + `arm64`, minos 12.0.
    Universal12,
    /// `arm64` only, minos 13.0.
    Arm64Only,
    /// `x86_64` only, minos 13.0.
    X86Only,
    /// `x86_64` minos 13.0 + `arm64` minos 14.0.
    Mixed13And14,
    /// `x86_64` built for 10.13 (`LC_VERSION_MIN_MACOSX`, no `LC_BUILD_VERSION`) + `arm64` 13.0.
    X86VersionMin,
    /// `x86_64` + `arm64` + `arm64e`, minos 13.0.
    ThreeSlices,
    /// `x86_64` + `arm64e`, minos 13.0: two slices, one of them not `arm64`.
    X86AndArm64e,
}

fn fixture_dir() -> &'static Path {
    static DIR: OnceLock<tempfile::TempDir> = OnceLock::new();
    DIR.get_or_init(|| tempfile::tempdir().unwrap()).path()
}

/// Compiles `int main` for `archs` with `-mmacosx-version-min=<min>` into the fixture dir.
/// Serializes fixture compiles: tests build bundles from several threads at once.
static COMPILE: Mutex<()> = Mutex::new(());

fn compile(name: &str, archs: &[&str], min: &str) -> PathBuf {
    let _guard = COMPILE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    compile_locked(name, archs, min)
}

fn compile_locked(name: &str, archs: &[&str], min: &str) -> PathBuf {
    let dir = fixture_dir();
    let out = dir.join(name);
    if out.exists() {
        return out;
    }
    let src = dir.join("main.c");
    if !src.exists() {
        fs::write(&src, "int main(void) { return 0; }\n").unwrap();
    }
    let mut cmd = Command::new("cc");
    for arch in archs {
        cmd.args(["-arch", arch]);
    }
    let tmp = dir.join(format!("{name}.tmp"));
    let res = cmd
        .arg(format!("-mmacosx-version-min={min}"))
        .arg(&src)
        .arg("-o")
        .arg(&tmp)
        .stderr(Stdio::piped())
        .output()
        .unwrap();
    assert!(
        res.status.success(),
        "cc {archs:?} {min}: {}",
        String::from_utf8_lossy(&res.stderr)
    );
    fs::rename(&tmp, &out).unwrap();
    out
}

/// The compiled fixture of `kind` (built once per process).
pub fn macho(kind: Macho) -> PathBuf {
    match kind {
        Macho::Universal13 => compile("u13", &["x86_64", "arm64"], "13.0"),
        Macho::Universal14 => compile("u14", &["x86_64", "arm64"], "14.0"),
        Macho::Universal12 => compile("u12", &["x86_64", "arm64"], "12.0"),
        Macho::Arm64Only => compile("arm64", &["arm64"], "13.0"),
        Macho::X86Only => compile("x86", &["x86_64"], "13.0"),
        Macho::ThreeSlices => compile("three", &["x86_64", "arm64", "arm64e"], "13.0"),
        Macho::X86AndArm64e => compile("x86e", &["x86_64", "arm64e"], "13.0"),
        Macho::Mixed13And14 => lipo(
            "mixed",
            &[("x86", "x86_64", "13.0"), ("arm14", "arm64", "14.0")],
        ),
        Macho::X86VersionMin => lipo(
            "vmin",
            &[("x86-1013", "x86_64", "10.13"), ("arm13", "arm64", "13.0")],
        ),
    }
}

/// Joins thin builds (`name`, arch, minos) into one fat file.
fn lipo(name: &str, slices: &[(&str, &str, &str)]) -> PathBuf {
    let _guard = COMPILE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let out = fixture_dir().join(name);
    if out.exists() {
        return out;
    }
    let thin: Vec<PathBuf> = slices
        .iter()
        .map(|(n, arch, min)| compile_locked(n, &[arch], min))
        .collect();
    let tmp = fixture_dir().join(format!("{name}.tmp"));
    let mut args = vec!["-create", "-output", tmp.to_str().unwrap()];
    args.extend(thin.iter().map(|p| p.to_str().unwrap()));
    sh("lipo", &args);
    fs::rename(&tmp, &out).unwrap();
    out
}

/// An edit that puts a `kind` Mach-O at `rel` (inside the bundle), executable.
pub fn put(rel: &'static str, kind: Macho) -> impl FnOnce(&Path) {
    move |app: &Path| {
        let dest = app.join(rel);
        fs::create_dir_all(dest.parent().unwrap()).unwrap();
        fs::copy(macho(kind), &dest).unwrap();
        fs::set_permissions(&dest, fs::Permissions::from_mode(0o755)).unwrap();
    }
}

/// The fixture Helper (task 030): universal, minos 13.0; `--version` prints
/// `OCUI_FIXTURE_HELPER_OUT` verbatim when set, else `helper <VERSION> (team-id <T>)\n` with `T` =
/// `OCUI_FIXTURE_TEAM` when set, else `TESTTEAM01` when `OCUI_STUB_RELEASE` is set (the stub
/// codesign's team), else `none`; it exits `OCUI_FIXTURE_HELPER_EXIT` (default 0).
pub fn fixture_helper() -> PathBuf {
    static HELPER: OnceLock<PathBuf> = OnceLock::new();
    HELPER
        .get_or_init(|| {
            let _guard = COMPILE
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let dir = fixture_dir();
            let src = dir.join("helper.c");
            fs::write(
                &src,
                r#"#include <stdio.h>
#include <stdlib.h>
#include <string.h>
int main(int argc, char **argv) {
    const char *code = getenv("OCUI_FIXTURE_HELPER_EXIT");
    if (argc > 1 && strcmp(argv[1], "--version") == 0) {
        const char *out = getenv("OCUI_FIXTURE_HELPER_OUT");
        const char *team = getenv("OCUI_FIXTURE_TEAM");
        if (out) { fputs(out, stdout); }
        else {
            if (!team) team = getenv("OCUI_STUB_RELEASE") ? "TESTTEAM01" : "none";
            printf("helper %s (team-id %s)\n", OCUI_VERSION, team);
        }
    }
    return code ? atoi(code) : 0;
}
"#,
            )
            .unwrap();
            let out = dir.join("fixture-helper");
            let res = Command::new("cc")
                .args([
                    "-arch",
                    "x86_64",
                    "-arch",
                    "arm64",
                    "-mmacosx-version-min=13.0",
                ])
                .arg(format!("-DOCUI_VERSION=\"{VERSION}\""))
                .arg(&src)
                .arg("-o")
                .arg(&out)
                .stderr(Stdio::piped())
                .output()
                .unwrap();
            assert!(
                res.status.success(),
                "cc helper: {}",
                String::from_utf8_lossy(&res.stderr)
            );
            out
        })
        .clone()
}

/// The Location usage text of both Info.plist keys (task 023).
pub const LOCATION_TEXT: &str =
    "OpenConnect UI reads the Wi-Fi network name to recognise your trusted networks.";

/// The bundled openconnect tree's files (task 031; `etc/gnutls-config`, task 031.02), relative to
/// the app; each is signed (codesign accepts only signed files under `Contents/Helpers/`).
pub const BUNDLED_OC: [&str; 4] = [
    "Contents/Helpers/openconnect/bin/openconnect",
    "Contents/Helpers/openconnect/etc/gnutls-config",
    "Contents/Helpers/openconnect/etc/vpnc-script",
    "Contents/Helpers/openconnect/etc/vpnc-wrapper",
];

/// Puts a minimal bundled openconnect tree (task 031) in an (unsigned) app: `bin/openconnect` (a
/// universal Mach-O loading only system libraries), the two `#!` scripts and the priority file
/// `gnutls-config` (task 031.02, 0644) under `etc/`, an empty
/// `lib/`, and `Contents/Resources/THIRD-PARTY.md` with the written offer and one row per file.
pub fn add_bundled_openconnect(app: &Path) {
    let tree = app.join("Contents/Helpers/openconnect");
    for d in ["bin", "etc", "lib"] {
        fs::create_dir_all(tree.join(d)).unwrap();
    }
    let bin = tree.join("bin/openconnect");
    fs::copy(macho(Macho::Universal13), &bin).unwrap();
    fs::set_permissions(&bin, fs::Permissions::from_mode(0o755)).unwrap();
    for name in ["vpnc-script", "vpnc-wrapper"] {
        let f = tree.join("etc").join(name);
        fs::write(&f, "#!/bin/sh\nexit 0\n").unwrap();
        fs::set_permissions(&f, fs::Permissions::from_mode(0o755)).unwrap();
    }
    let conf = tree.join("etc/gnutls-config");
    fs::write(&conf, "# priority file\n").unwrap();
    fs::set_permissions(&conf, fs::Permissions::from_mode(0o644)).unwrap();
    fs::create_dir_all(app.join("Contents/Resources")).unwrap();
    fs::write(
        app.join("Contents/Resources/THIRD-PARTY.md"),
        "# Third-party software\n\n## Written offer\n\nAsk.\n\n| File | Component | Version | Licence | Source |\n| --- | --- | --- | --- | --- |\n| bin/openconnect | openconnect | 9.21 | LGPL-2.1-only | https://example.invalid/oc |\n| etc/vpnc-script | vpnc-script | r | GPL-2.0-or-later | https://example.invalid/vs |\n| etc/vpnc-wrapper | openconnect-ui | 0 | MIT | https://example.invalid/ui |\n| etc/gnutls-config | openconnect-ui | 0 | MIT | https://example.invalid/ui |\n",
    )
    .unwrap();
}

/// The Helper's install scripts as `make bundle` copies them (task 029).
pub const HELPER_SCRIPTS: [(&str, &str); 3] = [
    ("install.sh", "packaging/app-helper-install.sh"),
    ("uninstall.sh", "packaging/app-helper-uninstall.sh"),
    ("helper-install.sh", "packaging/helper-install.sh"),
];

/// Copies [`HELPER_SCRIPTS`] into `<app>/Contents/Resources/helper/`, mode 0755.
pub fn add_helper_scripts(app: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let dir = app.join("Contents/Resources/helper");
    fs::create_dir_all(&dir).unwrap();
    for (name, src) in HELPER_SCRIPTS {
        let dest = dir.join(name);
        fs::copy(repo().join(src), &dest).unwrap();
        fs::set_permissions(&dest, fs::Permissions::from_mode(0o755)).unwrap();
    }
}

/// Builds a complete bundle in `dir` (with the bundled openconnect of
/// [`add_bundled_openconnect`] and the scripts of
/// [`add_helper_scripts`]); `edit` changes it before the ad-hoc signature (when `sign`).
pub fn bundle(dir: &Path, edit: impl FnOnce(&Path), sign: bool) -> PathBuf {
    let app = dir.join("Test.app");
    let macos = app.join("Contents/MacOS");
    fs::create_dir_all(&macos).unwrap();
    fs::copy(macho(Macho::Universal13), macos.join("agent")).unwrap();
    fs::copy(fixture_helper(), macos.join("helper")).unwrap();
    // Task 036: the command-line tool.
    fs::copy(macho(Macho::Universal13), macos.join("ocui")).unwrap();
    // A file in the bundle that is not a Mach-O: lipo can't read it, so it is skipped.
    fs::create_dir_all(app.join("Contents/Resources")).unwrap();
    fs::write(app.join("Contents/Resources/notes.txt"), "not code\n").unwrap();
    add_helper_scripts(&app);
    let plist = app.join("Contents/Info.plist");
    let p = plist.to_str().unwrap();
    sh("plutil", &["-create", "xml1", p]);
    for (key, kind, value) in [
        ("CFBundleIdentifier", "-string", ID),
        ("CFBundleExecutable", "-string", "agent"),
        ("CFBundlePackageType", "-string", "APPL"),
        ("CFBundleShortVersionString", "-string", VERSION),
        ("CFBundleVersion", "-string", "1"),
        ("LSUIElement", "-bool", "true"),
        ("LSMinimumSystemVersion", "-string", "13.0"),
        ("NSLocationUsageDescription", "-string", LOCATION_TEXT),
        (
            "NSLocationWhenInUseUsageDescription",
            "-string",
            LOCATION_TEXT,
        ),
    ] {
        sh("plutil", &["-insert", key, kind, value, p]);
    }
    add_bundled_openconnect(&app);
    edit(&app);
    if sign {
        for rel in BUNDLED_OC {
            let f = app.join(rel);
            if f.is_file() {
                sh(
                    "codesign",
                    &[
                        "--force",
                        "--sign",
                        "-",
                        "--timestamp=none",
                        f.to_str().unwrap(),
                    ],
                );
            }
        }
        sh(
            "codesign",
            &[
                "--force",
                "--sign",
                "-",
                "--timestamp=none",
                macos.join("helper").to_str().unwrap(),
            ],
        );
        let cli = format!("{ID}.cli");
        sh(
            "codesign",
            &[
                "--force",
                "--sign",
                "-",
                "--timestamp=none",
                "--identifier",
                &cli,
                macos.join("ocui").to_str().unwrap(),
            ],
        );
        sh(
            "codesign",
            &[
                "--force",
                "--sign",
                "-",
                "--timestamp=none",
                app.to_str().unwrap(),
            ],
        );
    }
    app
}

/// Runs `f` on each case in its own thread and returns the results in case order.
pub fn parallel<T: Send, R: Send>(cases: Vec<T>, f: impl Fn(T) -> R + Sync) -> Vec<R> {
    std::thread::scope(|s| {
        let handles: Vec<_> = cases.into_iter().map(|c| s.spawn(|| f(c))).collect();
        handles.into_iter().map(|h| h.join().unwrap()).collect()
    })
}

/// A temp dir whose path holds a space, so every script path must be quoted.
pub fn spaced_dir() -> tempfile::TempDir {
    tempfile::Builder::new()
        .prefix("dir with space ")
        .tempdir()
        .unwrap()
}

/// The stub `codesign`: records its argv, then runs `/usr/bin/codesign`, except (env, each the
/// basename of the file the call is about):
/// - signing (`--sign X`): `X` other than `-` becomes `-`, `--timestamp` becomes
///   `--timestamp=none` (no Developer ID on this Mac); `OCUI_SKIP` → exit 0 without signing;
///   `OCUI_STUB_FAIL_SIGN` → exit 1; `OCUI_STUB_NORUNTIME` → signed without `--options runtime`;
/// - display (`-d`) with `--entitlements`: passed through unchanged (task 031);
/// - other display (`-d`), only when `OCUI_STUB_RELEASE` is set: the ad-hoc output is rewritten as a
///   Developer ID one (flags without the ad-hoc bit, `Authority=…`, `Timestamp=…`), except
///   `OCUI_STUB_ADHOC` (left ad-hoc), `OCUI_STUB_NO_AUTHORITY` (no `Authority=` line),
///   `OCUI_STUB_NO_TIMESTAMP` (no `Timestamp=` line); a `.dmg` gets `OCUI_STUB_AUTHORITY` when set;
///   `TeamIdentifier=` becomes `OCUI_STUB_TEAM` (default `TESTTEAM01`, task 030).
const CODESIGN_STUB: &str = r#"#!/bin/bash
echo "codesign $*" >> "$OCUI_CALLS"
argv=("$@")
last=${argv[$((${#argv[@]} - 1))]}
name=${last##*/}
display=0
for a in "$@"; do
	case $a in -d | --display) display=1 ;; esac
done
if [ "$display" -eq 0 ]; then
	signing=0
	for a in "$@"; do
		case $a in --sign | -s) signing=1 ;; esac
	done
	if [ "$signing" -eq 1 ]; then
		[ -n "${OCUI_SKIP:-}" ] && [ "$name" = "$OCUI_SKIP" ] && exit 0
		[ -n "${OCUI_STUB_FAIL_SIGN:-}" ] && [ "$name" = "$OCUI_STUB_FAIL_SIGN" ] && { echo "stub: refusing to sign $name" >&2; exit 1; }
	fi
	out=()
	i=0
	while [ "$i" -lt "${#argv[@]}" ]; do
		a=${argv[$i]}
		case $a in
		--sign | -s) out+=(--sign -); i=$((i + 1)) ;;
		--timestamp) out+=(--timestamp=none) ;;
		--options)
			if [ -n "${OCUI_STUB_NORUNTIME:-}" ] && [ "$name" = "$OCUI_STUB_NORUNTIME" ]; then
				i=$((i + 1))
			else
				out+=(--options)
			fi
			;;
		*) out+=("$a") ;;
		esac
		i=$((i + 1))
	done
	exec /usr/bin/codesign "${out[@]}"
fi
for a in "$@"; do
	case $a in --entitlements) exec /usr/bin/codesign "$@" ;; esac
done
info=$(/usr/bin/codesign "$@" 2>&1)
status=$?
if [ -z "${OCUI_STUB_RELEASE:-}" ] || [ "$name" = "${OCUI_STUB_ADHOC:-}" ]; then
	printf '%s\n' "$info" >&2
	exit "$status"
fi
auth="Developer ID Application: Test (TESTTEAM01)"
case $name in *.dmg) [ -n "${OCUI_STUB_AUTHORITY:-}" ] && auth=$OCUI_STUB_AUTHORITY ;; esac
[ "$name" = "${OCUI_STUB_NO_AUTHORITY:-}" ] && auth=""
ts=1
[ "$name" = "${OCUI_STUB_NO_TIMESTAMP:-}" ] && ts=0
printf '%s\n' "$info" | awk -v auth="$auth" -v ts="$ts" -v team="${OCUI_STUB_TEAM:-TESTTEAM01}" '
	/^TeamIdentifier=/ { print "TeamIdentifier=" team; next }
	/^CodeDirectory / { sub(/flags=0x10002\(adhoc,runtime\)/, "flags=0x10000(runtime)"); sub(/flags=0x2\(adhoc\)/, "flags=0x0(none)") }
	$0 == "Signature=adhoc" {
		if (auth != "") { print "Authority=" auth; print "Authority=Developer ID Certification Authority" }
		if (ts == 1) print "Timestamp=Nov 30, 2026 at 12:00:00"
		next
	}
	{ print }' >&2
exit "$status"
"#;

/// The stub `xcrun`: records its argv. `notarytool submit` prints `OCUI_NOTARY_JSON` (default an
/// `Accepted` answer) and exits `OCUI_NOTARY_EXIT` (default 0); a submitted file whose name ends
/// with `OCUI_REJECT_SUFFIX` gets an `Invalid` answer and exit 1. `stapler staple` exits
/// `OCUI_STAPLE_EXIT` (default 0); `stapler validate` exits 65 for the file named
/// `OCUI_UNSTAPLED`, else 0. Anything else exits 64.
const XCRUN_STUB: &str = r#"#!/bin/bash
echo "xcrun $*" >> "$OCUI_CALLS"
uuid=2efe2717-52ef-43a5-96dc-0797e4ca1041
case "$1 $2" in
"notarytool submit")
	f=$3
	if [ -n "${OCUI_REJECT_SUFFIX:-}" ] && [[ $f == *"$OCUI_REJECT_SUFFIX" ]]; then
		printf '{"id":"%s","status":"Invalid","message":"Processing complete"}\n' "$uuid"
		exit 1
	fi
	if [ -n "${OCUI_NOTARY_JSON+set}" ]; then
		printf '%s\n' "$OCUI_NOTARY_JSON"
	else
		printf '{"id":"%s","status":"Accepted","message":"Processing complete"}\n' "$uuid"
	fi
	exit "${OCUI_NOTARY_EXIT:-0}"
	;;
"stapler staple") exit "${OCUI_STAPLE_EXIT:-0}" ;;
"stapler validate")
	f=$3
	[ -n "${OCUI_UNSTAPLED:-}" ] && [ "${f##*/}" = "$OCUI_UNSTAPLED" ] && exit 65
	exit 0
	;;
esac
exit 64
"#;

/// The stub `spctl`: records its argv; exits 3 (rejected) for the file named `OCUI_SPCTL_REJECT`.
const SPCTL_STUB: &str = r#"#!/bin/bash
echo "spctl $*" >> "$OCUI_CALLS"
argv=("$@")
last=${argv[$((${#argv[@]} - 1))]}
[ -n "${OCUI_SPCTL_REJECT:-}" ] && [ "${last##*/}" = "$OCUI_SPCTL_REJECT" ] && exit 3
exit 0
"#;

/// A dir of stub tools put first on `PATH`; each records `<tool> <args>` in `calls`.
pub struct Stubs {
    /// The stub dir.
    pub dir: tempfile::TempDir,
    /// The calls file (absent until a stub runs).
    pub calls: PathBuf,
}

impl Stubs {
    /// An empty stub dir.
    pub fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let calls = dir.path().join("calls");
        Self { dir, calls }
    }

    fn write(&self, tool: &str, body: &str) -> &Self {
        let path = self.dir.path().join(tool);
        fs::write(&path, body).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
        self
    }

    /// `tool` records its argv and exits 0, running nothing.
    pub fn record_only(&self, tool: &str) -> &Self {
        self.write(
            tool,
            &format!("#!/bin/sh\necho \"{tool} $*\" >> \"$OCUI_CALLS\"\n"),
        )
    }

    /// `tool` records its argv, then runs `/usr/bin/<tool>`.
    pub fn passthrough(&self, tool: &str) -> &Self {
        self.write(
            tool,
            &format!(
                "#!/bin/sh\necho \"{tool} $*\" >> \"$OCUI_CALLS\"\nexec /usr/bin/{tool} \"$@\"\n"
            ),
        )
    }

    /// The stub `codesign` (see [`CODESIGN_STUB`]).
    pub fn codesign(&self) -> &Self {
        self.write("codesign", CODESIGN_STUB)
    }

    /// The stub `xcrun` (see [`XCRUN_STUB`]).
    pub fn xcrun(&self) -> &Self {
        self.write("xcrun", XCRUN_STUB)
    }

    /// The stub `spctl` (see [`SPCTL_STUB`]).
    pub fn spctl(&self) -> &Self {
        self.write("spctl", SPCTL_STUB)
    }

    /// `PATH` with the stub dir first, then this process's `PATH`.
    pub fn path_var(&self) -> String {
        format!(
            "{}:{}",
            self.dir.path().display(),
            std::env::var("PATH").unwrap_or_default()
        )
    }

    /// The recorded calls, one per line (empty when no stub ran).
    pub fn calls(&self) -> Vec<String> {
        fs::read_to_string(&self.calls)
            .map_or_else(|_| Vec::new(), |s| s.lines().map(str::to_owned).collect())
    }

    /// A command for `script` (a repo path) under `/bin/bash` (macOS's bash 3.2), with this stub
    /// dir first on `PATH` and the calls file set.
    pub fn script(&self, script: &str) -> Command {
        let mut cmd = Command::new("/bin/bash");
        cmd.arg(repo().join(script))
            .env("PATH", self.path_var())
            .env("OCUI_CALLS", &self.calls);
        cmd
    }
}

/// A DMG mounted read-only at a temp dir; detached on drop.
pub struct Mounted {
    /// The mount point.
    pub dir: tempfile::TempDir,
}

/// Runs `hdiutil args`, asserting it succeeds; retried (at most 10 runs, 1 s apart) while it
/// fails with "Resource temporarily unavailable", as `packaging/lib.sh` `hdiutil_run` does: the
/// disk-image service refuses an attach while other tests create or attach images.
pub fn hdiutil(args: &[&str]) {
    for attempt in 1..=10 {
        let out = Command::new("/usr/bin/hdiutil")
            .args(args)
            .output()
            .unwrap();
        if out.status.success() {
            return;
        }
        let err = String::from_utf8_lossy(&out.stderr);
        assert!(
            attempt < 10 && err.contains("Resource temporarily unavailable"),
            "hdiutil {args:?}: {err}"
        );
        std::thread::sleep(std::time::Duration::from_secs(1));
    }
}

/// Mounts `dmg` read-only.
pub fn mount(dmg: &Path) -> Mounted {
    let dir = tempfile::tempdir().unwrap();
    hdiutil(&[
        "attach",
        "-quiet",
        "-readonly",
        "-nobrowse",
        "-noautoopen",
        "-noverify",
        "-mountpoint",
        dir.path().to_str().unwrap(),
        dmg.to_str().unwrap(),
    ]);
    Mounted { dir }
}

impl Drop for Mounted {
    fn drop(&mut self) {
        let mnt = self.dir.path();
        let ok = Command::new("/usr/bin/hdiutil")
            .args(["detach", "-quiet"])
            .arg(mnt)
            .status()
            .is_ok_and(|s| s.success());
        if !ok {
            let _ = Command::new("/usr/bin/hdiutil")
                .args(["detach", "-quiet", "-force"])
                .arg(mnt)
                .status();
        }
    }
}

/// `codesign -d --verbose=2 <file>` (its report is on stderr) and the exit code.
pub fn display(file: &Path) -> (Option<i32>, String) {
    let out = Command::new("/usr/bin/codesign")
        .args(["-d", "--verbose=2"])
        .arg(file)
        .output()
        .unwrap();
    (
        out.status.code(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

/// Whether `codesign --verify --strict [--deep] <path>` passes.
pub fn verifies(path: &Path, deep: bool) -> bool {
    let mut cmd = Command::new("/usr/bin/codesign");
    cmd.args(["--verify", "--strict"]);
    if deep {
        cmd.arg("--deep");
    }
    cmd.arg(path).output().unwrap().status.success()
}

/// Puts the release fixture's extra files in an (unsigned) app: an unsigned Mach-O
/// `Contents/Helpers/tool`, a `0644` Mach-O `Contents/Helpers/lib/libx.dylib`, a `#!` script
/// `Contents/Helpers/wrap.sh`, a `0644` `#!` file `Contents/Helpers/etc/script`.
pub fn add_release_extras(app: &Path) {
    let helpers = app.join("Contents/Helpers");
    fs::create_dir_all(helpers.join("lib")).unwrap();
    fs::create_dir_all(helpers.join("etc")).unwrap();
    let tool = helpers.join("tool");
    fs::copy(macho(Macho::Universal13), &tool).unwrap();
    sh(
        "/usr/bin/codesign",
        &["--remove-signature", tool.to_str().unwrap()],
    );
    let lib = helpers.join("lib/libx.dylib");
    fs::copy(macho(Macho::Universal13), &lib).unwrap();
    fs::set_permissions(&lib, fs::Permissions::from_mode(0o644)).unwrap();
    let wrap = helpers.join("wrap.sh");
    fs::write(&wrap, "#!/bin/sh\nexit 0\n").unwrap();
    fs::set_permissions(&wrap, fs::Permissions::from_mode(0o755)).unwrap();
    let script = helpers.join("etc/script");
    fs::write(&script, "#!/bin/sh\nexit 0\n").unwrap();
    fs::set_permissions(&script, fs::Permissions::from_mode(0o644)).unwrap();
}

/// The code files of the release fixture (relative to the app).
pub const RELEASE_CODE_FILES: [&str; 10] = [
    "Contents/MacOS/agent",
    "Contents/MacOS/helper",
    "Contents/Helpers/openconnect/bin/openconnect",
    "Contents/Helpers/openconnect/etc/gnutls-config",
    "Contents/Helpers/openconnect/etc/vpnc-script",
    "Contents/Helpers/openconnect/etc/vpnc-wrapper",
    "Contents/Helpers/tool",
    "Contents/Helpers/lib/libx.dylib",
    "Contents/Helpers/wrap.sh",
    "Contents/Helpers/etc/script",
];

/// The Mach-O files of [`bundle`]'s fixture (relative to the app) that a one-architecture release
/// (task 034, `RELEASE_ARCH`) thins: the three Rust binaries and the bundled openconnect.
pub const APP_MACHOS: [&str; 4] = [
    "Contents/MacOS/agent",
    "Contents/MacOS/helper",
    "Contents/MacOS/ocui",
    "Contents/Helpers/openconnect/bin/openconnect",
];

/// An edit that thins every file of [`APP_MACHOS`] to `arch` (`lipo -thin`), as `make bundle`
/// with `RELEASE_ARCH=<arch>` lays the app out (task 034).
pub fn thin_all(arch: &'static str) -> impl FnOnce(&Path) {
    move |app: &Path| {
        for rel in APP_MACHOS {
            let f = app.join(rel);
            let p = f.to_str().unwrap();
            sh("lipo", &[p, "-thin", arch, "-output", p]);
        }
    }
}

/// An edit that sets `LSMinimumSystemVersion` to the string `min`.
pub fn set_min_macos(min: &'static str) -> impl FnOnce(&Path) {
    move |app: &Path| {
        let plist = app.join("Contents/Info.plist");
        sh(
            "plutil",
            &[
                "-replace",
                "LSMinimumSystemVersion",
                "-string",
                min,
                plist.to_str().unwrap(),
            ],
        );
    }
}
