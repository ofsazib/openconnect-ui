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

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use ocui_test_support::helper_imports::{
    ARM64_KERNEL_ENTRY, Build, Segments, X86_64_INT_VECTORS, X86_64_KERNEL_ENTRY,
    instruction_violations, is_kernel_entry, segment_violations,
};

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

fn text_of(bytes: &[u8]) -> String {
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
            let err = text_of(&out.stderr);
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

/// G5 kernel-entry rows (review r3 finding 1): the reviewer's raw-syscall listener (`socket`,
/// `bind`, `listen` by inline `svc #0x80` / `syscall`, no import) is refused in each slice, on the
/// universal file and on the two per-triple slices.
#[test]
fn raw_syscall_listener_is_refused_in_each_slice() {
    let target = build_fixture();
    let dir = tempfile::tempdir().unwrap();
    let fat = universal(&target, "asm_listener", dir.path());
    let thin = TRIPLES.map(|(triple, _)| slice(&target, triple, "asm_listener"));
    let wants = [("arm64", "svc #0x80"), ("x86_64", "syscall")];
    for (files, per_arch) in [
        (vec![fat.as_path()], [fat.as_path(), fat.as_path()]),
        (
            vec![thin[0].as_path(), thin[1].as_path()],
            [thin[0].as_path(), thin[1].as_path()],
        ),
    ] {
        let out = check(&files);
        let err = text_of(&out.stderr);
        assert_eq!(out.status.code(), Some(1), "{err}");
        for ((arch, insn), file) in wants.iter().zip(per_arch) {
            let prefix = format!(
                "helper-imports: {}: {arch}: kernel-entry instruction {insn:?} in (__TEXT,__text) at 0x",
                file.display()
            );
            assert_eq!(
                err.lines().filter(|l| l.starts_with(&prefix)).count(),
                3,
                "{prefix}: {err}"
            );
        }
    }
}

/// G5 kernel-entry sibling rows (review r3 finding 1): the other kernel-entry forms in
/// `__TEXT,__text` (`arm64` `svc` with other immediates, `hvc`, `smc`; `x86_64` `sysenter`, `int`
/// 0x80–0x82), a raw system call in `global_asm!`, the raw-syscall listener in a `__TEXT`
/// section of its own (which `otool -tv` does not show) and in a segment of its own: each refused
/// in the slices that hold it.
#[test]
fn kernel_entry_siblings_are_refused() {
    let target = build_fixture();
    let dir = tempfile::tempdir().unwrap();
    let text = |insn: &str| format!("kernel-entry instruction {insn:?} in (__TEXT,__text) at 0x");
    let rows: &[(&str, &[(&str, String)])] = &[
        (
            "kernel_entry_forms",
            &[
                ("arm64", text("svc #0")),
                ("arm64", text("svc #0xffff")),
                ("arm64", text("hvc #0")),
                ("arm64", text("smc #0")),
                ("x86_64", text("sysenter")),
                ("x86_64", text("int $0x80")),
                ("x86_64", text("int $0x81")),
                ("x86_64", text("int $0x82")),
            ],
        ),
        (
            "global_asm",
            &[("arm64", text("svc #0x80")), ("x86_64", text("syscall"))],
        ),
        (
            "custom_section",
            &[
                (
                    "arm64",
                    "section (__TEXT,__g5text) outside the list".to_owned(),
                ),
                (
                    "x86_64",
                    "section (__TEXT,__g5text) outside the list".to_owned(),
                ),
            ],
        ),
        (
            "custom_segment",
            &[
                ("arm64", "segment __G5X outside the list".to_owned()),
                ("x86_64", "segment __G5X outside the list".to_owned()),
            ],
        ),
    ];
    for (bin, wants) in rows {
        let fat = universal(&target, bin, dir.path());
        let out = check(&[&fat]);
        let err = text_of(&out.stderr);
        assert_eq!(out.status.code(), Some(1), "{bin}: {err}");
        for (arch, want) in *wants {
            let line = format!("helper-imports: {}: {arch}: {want}", fat.display());
            assert!(
                err.lines().any(|l| l.starts_with(&line)),
                "{bin}: {line} missing: {err}"
            );
        }
        assert_eq!(err.lines().count(), wants.len(), "{bin}: {err}");
    }
    // `otool -tv` (the `__TEXT,__text` section only) does not show the custom section's
    // `svc` / `syscall`: the section list is what refuses it.
    for (triple, insn) in [
        ("aarch64-apple-darwin", "\tsvc\t"),
        ("x86_64-apple-darwin", "\tsyscall"),
    ] {
        let file = slice(&target, triple, "custom_section");
        let tv = Command::new("/usr/bin/otool")
            .arg("-tv")
            .arg(&file)
            .output()
            .unwrap();
        assert!(tv.status.success());
        assert!(!text_of(&tv.stdout).contains(insn), "{triple}");
    }
}

/// The bytes of `(__TEXT,section)` in `file` (`otool -s`: `arm64` prints 32-bit little-endian
/// words, `x86_64` single bytes) and the address of the first one.
fn section_bytes(file: &Path, section: &str) -> (u64, Vec<u8>) {
    let out = Command::new("/usr/bin/otool")
        .args(["-s", "__TEXT", section])
        .arg(file)
        .output()
        .unwrap();
    assert!(out.status.success(), "{section}");
    let text = text_of(&out.stdout);
    let mut lines = text.lines();
    assert_eq!(lines.next(), Some(format!("{}:", file.display()).as_str()));
    assert_eq!(
        lines.next(),
        Some(format!("Contents of (__TEXT,{section}) section").as_str())
    );
    let mut start = None;
    let mut bytes = Vec::new();
    for line in lines {
        let (addr, dump) = line.split_once('\t').unwrap();
        let addr = u64::from_str_radix(addr, 16).unwrap();
        let base = *start.get_or_insert(addr);
        assert_eq!(addr, base + bytes.len() as u64, "{section}: gap at {line}");
        for token in dump.split_whitespace() {
            match token.len() {
                8 => bytes.extend(u32::from_str_radix(token, 16).unwrap().to_le_bytes()),
                2 => bytes.push(u8::from_str_radix(token, 16).unwrap()),
                _ => panic!("{section}: unparsed otool -s token {token:?}"),
            }
        }
    }
    (start.unwrap(), bytes)
}

/// How many kernel-entry instructions `code` holds: `arm64` `svc` words (any immediate) at
/// 4-byte steps; `x86_64` `syscall` (`0f 05`) at any offset.
fn kernel_entries(arch: &str, code: &[u8]) -> usize {
    match arch {
        "arm64" => code
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|w| u32::from_le_bytes(**w) & 0xffe0_001f == 0xd400_0001)
            .count(),
        "x86_64" => code.windows(2).filter(|w| *w == [0x0f, 0x05]).count(),
        _ => panic!("architecture {arch} outside the list"),
    }
}

/// The listener's length in bytes: `arm64` 7 instructions (`mov`, `svc` three times, `ret`);
/// `x86_64` three times `xor eax, eax` (2), `mov al, n` (2), `bts eax, 25` (4), `syscall` (2),
/// then `ret` (1).
fn listener_len(arch: &str) -> usize {
    match arch {
        "arm64" => 28,
        "x86_64" => 31,
        _ => panic!("architecture {arch} outside the list"),
    }
}

/// G5 stated limit (review r4 finding 1, review r5 findings 1 and 2, Known limit 11): the
/// raw-syscall listener (`socket`, `bind`, `listen`: three kernel-entry instructions) placed in a
/// listed `__TEXT` data section and called from `main` passes G5 (exit 0, the `ok` line), since
/// those sections are on `TEXT_SECTIONS` and only `CODE_SECTIONS` are disassembled. Rows: by
/// `global_asm!` into `__const`, `__cstring` and `__gcc_except_tab` (`data_section_asm`); by an
/// `asm!` `.pushsection` directive into `__const` (`asm_section`); by a naked function's
/// `#[link_section]` into `__const` (`naked_section`). Each row is checked to be real in both
/// slices: the symbol sits in its section (`nm -m`) and the section's bytes at the symbol hold
/// the three kernel-entry instructions (`otool -s`). A stricter check turns this row red: a
/// deliberate change, made with Known limit 11.
#[test]
fn code_in_a_listed_text_data_section_passes_stated_limit() {
    let target = build_fixture();
    let dir = tempfile::tempdir().unwrap();
    // (fixture binary, section, symbol)
    let rows = [
        ("data_section_asm", "__const", "_g5_const"),
        ("data_section_asm", "__cstring", "_g5_cstring"),
        ("data_section_asm", "__gcc_except_tab", "_g5_except"),
        ("asm_section", "__const", "_g5_asm"),
        ("naked_section", "__const", "_g5_naked"),
    ];
    for (bin, section, symbol) in rows {
        for (triple, arch) in TRIPLES {
            let file = slice(&target, triple, bin);
            let nm = Command::new("/usr/bin/nm")
                .arg("-m")
                .arg(&file)
                .output()
                .unwrap();
            assert!(nm.status.success(), "{triple}");
            let want = format!(" (__TEXT,{section}) external {symbol}");
            let nm = text_of(&nm.stdout);
            let line = nm
                .lines()
                .find(|l| l.ends_with(&want))
                .unwrap_or_else(|| panic!("{bin} {triple}: {want} missing"));
            let addr = u64::from_str_radix(line.split_once(' ').unwrap().0, 16).unwrap();
            let (start, bytes) = section_bytes(&file, section);
            let from = usize::try_from(addr - start).unwrap();
            let code = &bytes[from..bytes.len().min(from + listener_len(arch))];
            assert_eq!(
                kernel_entries(arch, code),
                3,
                "{bin} {triple}: {symbol} in (__TEXT,{section}) holds {code:02x?}"
            );
        }
    }
    let bins: std::collections::BTreeSet<&str> = rows.iter().map(|(bin, _, _)| *bin).collect();
    for bin in bins {
        let fat = universal(&target, bin, dir.path());
        let out = check(&[&fat]);
        assert_eq!(
            out.status.code(),
            Some(0),
            "{bin}: {}",
            text_of(&out.stderr)
        );
        assert_eq!(text_of(&out.stderr), "", "{bin}");
        assert_eq!(
            text_of(&out.stdout),
            format!("helper-imports: ok {}\n", fat.display())
        );
    }
}

/// An `otool -l` text of one slice: the header, then `Load command` blocks built from `body`.
fn otool_l(body: &str) -> String {
    format!("/zz/helper:\n{body}")
}

/// A segment block (`LC_SEGMENT_64` unless `cmd` says otherwise) with `sections` after it.
fn seg(n: u32, cmd: &str, name: &str, prot: &str, sections: &[(&str, &str)]) -> String {
    let mut s = format!(
        "Load command {n}\n      cmd {cmd}\n  cmdsize 72\n  segname {name}\n   vmaddr 0x0\n   vmsize 0x0\n  fileoff 0\n filesize 0\n  maxprot {prot}\n initprot {prot}\n   nsects {}\n    flags 0x0\n",
        sections.len()
    );
    for (sect, segname) in sections {
        let _ = write!(
            s,
            "Section\n  sectname {sect}\n   segname {segname}\n      addr 0x0\n      size 0x0\n    offset 0\n     align 2^2 (4)\n    reloff 0\n    nreloc 0\n     flags 0x80000400\n reserved1 0\n reserved2 0\n"
        );
    }
    s
}

/// The segments of a passing slice: `__TEXT` (r-x) with `__text` and `__stubs`, `__DATA` (rw-),
/// and a non-segment command whose lines are not read.
fn good_body() -> String {
    [
        seg(0, "LC_SEGMENT_64", "__PAGEZERO", "0x00000000", &[]),
        seg(
            1,
            "LC_SEGMENT_64",
            "__TEXT",
            "0x00000005",
            &[("__text", "__TEXT"), ("__stubs", "__TEXT")],
        ),
        seg(2, "LC_SEGMENT_64", "__DATA", "0x00000003", &[("__data", "__DATA")]),
        "Load command 3\n          cmd LC_LOAD_DYLIB\n      cmdsize 48\n         name /usr/lib/libSystem.B.dylib (offset 24)\n   time stamp 2 Thu Jan  1 06:00:02 1970\n".to_owned(),
    ]
    .concat()
}

/// A `__TEXT` segment (r-x) holding `__text` and `sects`.
fn text_with(sects: &[(&str, &str)]) -> String {
    let mut all = vec![("__text", "__TEXT")];
    all.extend_from_slice(sects);
    seg(1, "LC_SEGMENT_64", "__TEXT", "0x00000005", &all)
}

/// `segment_table`'s off-list rows: (body, build, the one violation line).
fn segment_rows() -> Vec<(String, Build, &'static str)> {
    vec![
        (
            [
                text_with(&[]),
                seg(2, "LC_SEGMENT_64", "__ZZ_TEST_DEFINED", "0x00000003", &[]),
            ]
            .concat(),
            Build::TestRun,
            "segment __ZZ_TEST_DEFINED outside the list",
        ),
        (
            [
                text_with(&[]),
                seg(2, "LC_SEGMENT_64", "__LLVM_COV", "0x00000003", &[]),
            ]
            .concat(),
            Build::Shipped,
            "segment __LLVM_COV outside the list",
        ),
        (
            text_with(&[("__zz_test_defined", "__TEXT")]),
            Build::TestRun,
            "section (__TEXT,__zz_test_defined) outside the list",
        ),
        (
            text_with(&[("__init_offsets", "__TEXT")]),
            Build::Shipped,
            "section (__TEXT,__init_offsets) outside the list",
        ),
        (
            [
                text_with(&[]),
                seg(2, "LC_SEGMENT_64", "__DATA", "0x00000007", &[]),
            ]
            .concat(),
            Build::Shipped,
            "segment __DATA is executable (maxprot 0x7, initprot 0x7)",
        ),
        (
            [
                text_with(&[]),
                seg(2, "LC_SEGMENT_64", "__DATA", "0x00000004", &[]),
            ]
            .concat(),
            Build::Shipped,
            "segment __DATA is executable (maxprot 0x4, initprot 0x4)",
        ),
        (
            [
                text_with(&[]),
                seg(2, "LC_SEGMENT", "__TEXT", "0x00000005", &[]),
            ]
            .concat(),
            Build::Shipped,
            "load command LC_SEGMENT outside the list",
        ),
    ]
}

/// `segment_table`'s malformed rows: (body, build, the one violation line).
fn malformed_segment_rows() -> Vec<(String, Build, &'static str)> {
    vec![
        (
            seg(
                1,
                "LC_SEGMENT_64",
                "__TEXT",
                "0x00000005",
                &[("__stubs", "__TEXT")],
            ),
            Build::Shipped,
            "no (__TEXT,__text) section",
        ),
        (
            text_with(&[("__zz", "__DATA")]),
            Build::Shipped,
            "section (__DATA,__zz) outside its segment",
        ),
        (
            text_with(&[]).replace("   nsects 1\n", "   nsects 2\n"),
            Build::Shipped,
            "segment __TEXT: 1 sections where nsects is 2",
        ),
        (
            text_with(&[]).replace("  maxprot 0x00000005\n", "  maxprot rwx\n"),
            Build::Shipped,
            "segment block Some(\"__TEXT\") without segname, maxprot, initprot or nsects",
        ),
        (
            text_with(&[("__stubs", "__TEXT")]).replace("  sectname __stubs\n", ""),
            Build::Shipped,
            "section block without sectname or segname",
        ),
        (
            [
                text_with(&[]),
                seg(2, "LC_SEGMENT_64", "__DATA", "0x00000003", &[])
                    .replace("      cmd LC_SEGMENT_64\n", ""),
            ]
            .concat(),
            Build::Shipped,
            "load command without cmd",
        ),
        (
            text_with(&[]).replace("    reloff 0\n", "    zz_test_defined 0\n"),
            Build::Shipped,
            "unparsed otool -l line \"    zz_test_defined 0\"",
        ),
        (
            text_with(&[]).replace("    reloff 0\n", "    reloff\n"),
            Build::Shipped,
            "unparsed otool -l line \"    reloff\"",
        ),
        (
            ["stray line\n".to_owned(), text_with(&[])].concat(),
            Build::Shipped,
            "unparsed otool -l line \"stray line\"",
        ),
        (
            text_with(&[]).replace("Load command 1\n", "Load command x\n"),
            Build::Shipped,
            "unparsed otool -l line \"Load command x\"",
        ),
        (
            [
                "Load command 0\n      cmd LC_UUID\nSection\n".to_owned(),
                text_with(&[]),
            ]
            .concat(),
            Build::Shipped,
            "unparsed otool -l line \"Section\"",
        ),
    ]
}

/// G5 segment and section lists (`segment_violations`, review r3 finding 1): what passes, and
/// the default branch on test-defined names and on each malformed shape.
#[test]
fn segment_table() {
    let good = segment_violations(&otool_l(&good_body()), Build::Shipped);
    assert_eq!(
        good,
        Segments {
            violations: vec![],
            code_sections: vec!["__text".to_owned(), "__stubs".to_owned()],
        }
    );
    for (body, build, want) in segment_rows().into_iter().chain(malformed_segment_rows()) {
        let got = segment_violations(&otool_l(&body), build);
        assert_eq!(got.violations, vec![want.to_owned()], "{want}\n{body}");
    }
    for header in ["", "  /zz/helper:", "/zz/helper"] {
        let got = segment_violations(&format!("{header}\n{}", good_body()), Build::Shipped);
        assert_eq!(
            got.violations,
            vec![format!("unparsed otool -l header {:?}", Some(header))]
        );
    }
    assert_eq!(
        segment_violations("", Build::Shipped).violations,
        vec![
            "unparsed otool -l header None".to_owned(),
            "no (__TEXT,__text) section".to_owned()
        ]
    );
}

/// G5 kernel-entry words (`is_kernel_entry`): every listed word refused on its architecture,
/// with operands and after a prefix; the other architecture's words, other `int` vectors and
/// ordinary instructions pass; any architecture off the list (test-defined) refuses all.
#[test]
fn kernel_entry_table() {
    for w in ARM64_KERNEL_ENTRY {
        for insn in [w.to_string(), format!("{w}\t#0x80"), format!("{w}\t#0x0")] {
            assert!(is_kernel_entry("arm64", &insn), "{insn}");
        }
        assert!(!is_kernel_entry("x86_64", w), "{w}");
    }
    for w in X86_64_KERNEL_ENTRY {
        for insn in [w.to_string(), format!("rep {w}"), format!("data16\t{w}")] {
            assert!(is_kernel_entry("x86_64", &insn), "{insn}");
        }
        assert!(!is_kernel_entry("arm64", w), "{w}");
    }
    for v in X86_64_INT_VECTORS {
        assert!(is_kernel_entry("x86_64", &format!("int\t{v}")), "{v}");
    }
    for (arch, insn) in [
        ("x86_64", "int\t$0xff"),
        ("x86_64", "int\t$0x3"),
        ("x86_64", "int3"),
        ("x86_64", "ud2"),
        ("x86_64", "callq\t0x100207380"),
        ("x86_64", ".byte 0xff #bad opcode"),
        ("arm64", "brk\t#0x1"),
        ("arm64", "adrp\tx16, 185 ; 0x100284000"),
        ("arm64", "svcx"),
    ] {
        assert!(!is_kernel_entry(arch, insn), "{arch} {insn}");
    }
    for arch in ["arm64e", "i386", "", "zz_test_defined_arch"] {
        assert!(is_kernel_entry(arch, "nop"), "{arch}");
    }
}

/// G5 disassembly parser (`instruction_violations`): a passing section; each kernel-entry line
/// named with its section and address; every malformed header or line and an empty section
/// refused.
#[test]
fn instruction_table() {
    let head = "/zz/helper:\n(__TEXT,__text) section\n";
    let ok = "_main:\n0000000100000900\tstp\tx26, x25, [sp, #-0x50]!\n0000000100000904\tret\n";
    assert_eq!(
        instruction_violations(&format!("{head}{ok}"), "__text", "arm64"),
        Vec::<String>::new()
    );
    assert_eq!(
        instruction_violations(
            "/zz/helper:\nContents of (__TEXT,__stubs) section\n0000000100207570\tjmpq\t*0x86aa2(%rip)\n",
            "__stubs",
            "x86_64"
        ),
        Vec::<String>::new()
    );
    let rows: &[(&str, &str, &str, &str)] = &[
        (
            "arm64",
            "__text",
            "/zz/helper:\n(__TEXT,__text) section\n00000001000008f8\tsvc\t#0x80\n",
            "kernel-entry instruction \"svc #0x80\" in (__TEXT,__text) at 0x00000001000008f8",
        ),
        (
            "x86_64",
            "__stubs",
            "/zz/helper:\nContents of (__TEXT,__stubs) section\n00000001000008ca\tsyscall\n",
            "kernel-entry instruction \"syscall\" in (__TEXT,__stubs) at 0x00000001000008ca",
        ),
        (
            "arm64",
            "__text",
            "/zz/helper:\n(__TEXT,__text) section\n0000000100000900\tret\n0000000100000904 svc #0x80\n",
            "unparsed otool -v -s line \"0000000100000904 svc #0x80\"",
        ),
        (
            "arm64",
            "__text",
            "/zz/helper:\n(__TEXT,__text) section\n0000000100000900\tret\n00000100000904\tsvc\t#0x80\n",
            "unparsed otool -v -s line \"00000100000904\\tsvc\\t#0x80\"",
        ),
        (
            "arm64",
            "__text",
            "/zz/helper:\n(__TEXT,__text) section\n0000000100000900\tret\nzz\tlabel:\n",
            "unparsed otool -v -s line \"zz\\tlabel:\"",
        ),
        (
            "arm64",
            "__text",
            "/zz/helper:\n(__TEXT,__text) section\n0000000100000900\tret\n0000000100000904\t \n",
            "unparsed otool -v -s line \"0000000100000904\\t \"",
        ),
        (
            "arm64",
            "__text",
            "/zz/helper:\n(__TEXT,__text) section\n_main:\n",
            "no instruction in (__TEXT,__text)",
        ),
        (
            "arm64",
            "__text",
            "/zz/helper:\n(__TEXT,__stubs) section\n0000000100000900\tret\n",
            "unparsed otool -v -s header Some(\"(__TEXT,__stubs) section\")",
        ),
        (
            "arm64",
            "__text",
            "/zz/helper\n(__TEXT,__text) section\n0000000100000900\tret\n",
            "unparsed otool -v -s header Some(\"/zz/helper\")",
        ),
    ];
    for (arch, section, text, want) in rows {
        assert_eq!(
            instruction_violations(text, section, arch),
            vec![(*want).to_owned()],
            "{text}"
        );
    }
    assert_eq!(
        instruction_violations("", "__text", "arm64"),
        vec![
            "unparsed otool -v -s header None".to_owned(),
            "unparsed otool -v -s header None".to_owned(),
            "no instruction in (__TEXT,__text)".to_owned(),
        ]
    );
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
            text_of(&out.stderr),
            "usage: helper-imports <helper binary>...\n"
        );
    }

    let target = build_fixture();
    let dir = tempfile::tempdir().unwrap();
    let clean = universal(&target, "clean", dir.path());
    let out = check(&[&clean]);
    assert_eq!(out.status.code(), Some(0), "{}", text_of(&out.stderr));
    assert_eq!(
        text_of(&out.stdout),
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
        let err = text_of(&out.stderr);
        assert_eq!(out.status.code(), Some(1), "{}: {err}", file.display());
        assert_eq!(
            text_of(&out.stdout),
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
    assert_eq!(out.status.code(), Some(0), "{}", text_of(&out.stderr));
    text_of(&out.stdout)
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
            text_of(&out.stderr),
            "usage: bash scripts/helper-imports.sh [--no-build]\n",
            "{args:?}"
        );
    }
}
