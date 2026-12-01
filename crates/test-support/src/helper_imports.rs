//! G5 (task 030.02): the Helper binary's closed import, library, segment and section lists and
//! its kernel-entry instruction check, run per architecture slice of a Mach-O file.
//!
//! [`file_violations`] reads `/usr/bin/lipo -archs`, then for each slice `/usr/bin/nm -u -j -arch`,
//! `/usr/bin/otool -L -arch`, `/usr/bin/otool -l -arch` and, per [`CODE_SECTIONS`] entry the slice
//! holds, `/usr/bin/otool -v -s __TEXT <section> -arch`, and returns one line per violation.
//! Passes, per slice (closed lists): an `arm64` slice imports only [`IMPORTS`]; an `x86_64` slice
//! only [`IMPORTS`] and [`X86_64_IMPORTS`]; [`Build::TestRun`] (the coverage-instrumented binary
//! of `make test`) also [`COVERAGE_RUNTIME_IMPORTS`]; every slice links only [`LIBRARIES`],
//! imports [`HELPER_IDENTITY`], holds only [`SEGMENTS`] ([`Build::TestRun`] also
//! [`COVERAGE_SEGMENTS`]) of which only [`EXECUTABLE_SEGMENT`] is executable, holds only
//! [`TEXT_SECTIONS`] in `__TEXT` ([`Build::TestRun`] also [`COVERAGE_TEXT_SECTIONS`]), and holds
//! no kernel-entry instruction ([`is_kernel_entry`]: `arm64` `svc`, `hvc`, `smc`; `x86_64`
//! `syscall`, `sysenter`, `int $0x80`-`$0x82`) in its disassembled [`CODE_SECTIONS`]. Refused
//! (the default branch): any other import, library, segment or `__TEXT` section, a slice of any
//! other architecture, any `nm`, `otool -L`, `otool -l` or disassembly line the parser does not
//! recognise, a tool that fails or prints nothing, and a file `lipo` cannot read.
//!
//! A listening socket made through libSystem or a framework (std, tokio, nix, another crate, C
//! code) needs libSystem's `socket` and `bind` or `listen`, or a framework listener (Network,
//! `CFSocket`, launchd socket activation); none of these is listed. One made of raw system calls
//! needs a kernel-entry instruction, refused in `__TEXT,__text` and `__TEXT,__stubs` (the
//! disassembled [`CODE_SECTIONS`]); code in a `__TEXT` section off the list or in a segment off
//! the list is refused by the section and segment lists. Not checked (task 030.02 Known limit
//! 11): code placed in a listed `__TEXT` data section (`__const`, `__cstring`,
//! `__gcc_except_tab`, `__eh_frame`, `__unwind_info`) by `global_asm!`, an `asm!` section
//! directive or a naked function's `#[link_section]` (each needs `unsafe`), instruction bytes held as data and run (a constant jumped to, or memory made executable at run
//! time; both need `unsafe`), an `x86_64` instruction hidden from `otool`'s linear disassembly by
//! overlapping bytes, a run-time `dlsym` lookup, programs the Helper spawns and sockets inside the
//! linked system libraries.
//!
//! Callers: `crates/helper/tests/binary_imports.rs` (the binary of the test run), and the
//! `helper-imports` binary of this crate, which `scripts/helper-imports.sh` runs on the release
//! Helper of both architectures in `make check` (`make helper-imports`) and in `make bundle`
//! before `packaging/bundle.sh` joins them.

use std::path::Path;
use std::process::Command;

/// The import every Helper slice holds (the XPC listener, task 030.01): a slice without it is not
/// the Helper and is refused.
pub const HELPER_IDENTITY: &str = "_xpc_connection_create_mach_service";

/// The build a binary comes from: it picks which lists pass.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Build {
    /// A build that ships or is installed (`--release`): the coverage runtime's imports are
    /// refused.
    Shipped,
    /// The Helper of a test run (debug, or coverage-instrumented under `make test`): also allows
    /// [`COVERAGE_RUNTIME_IMPORTS`].
    TestRun,
}

/// Every symbol the Helper imports today in an `arm64` slice (debug and release builds import the
/// same set); an `x86_64` slice imports these with [`X86_64_IMPORTS`] in place of some.
pub const IMPORTS: &[&str] = &[
    "_CCRandomGenerateBytes",
    "__Block_copy",
    "__Block_release",
    "__NSConcreteStackBlock",
    "__NSGetArgc",
    "__NSGetArgv",
    "__NSGetEnviron",
    "__Unwind_Backtrace",
    "__Unwind_DeleteException",
    "__Unwind_GetCFA",
    "__Unwind_GetDataRelBase",
    "__Unwind_GetIP",
    "__Unwind_GetIPInfo",
    "__Unwind_GetLanguageSpecificData",
    "__Unwind_GetRegionStart",
    "__Unwind_GetTextRelBase",
    "__Unwind_RaiseException",
    "__Unwind_Resume",
    "__Unwind_SetGR",
    "__Unwind_SetIP",
    "___error",
    "__dyld_get_image_header",
    "__dyld_get_image_name",
    "__dyld_get_image_vmaddr_slide",
    "__dyld_image_count",
    "__exit",
    "__tlv_atexit",
    "__tlv_bootstrap",
    "__xpc_error_connection_interrupted",
    "__xpc_error_connection_invalid",
    "__xpc_error_peer_code_signing_requirement",
    "__xpc_type_connection",
    "__xpc_type_data",
    "__xpc_type_dictionary",
    "__xpc_type_error",
    "_abort",
    "_acl_add_flag_np",
    "_acl_add_perm",
    "_acl_clear_flags_np",
    "_acl_clear_perms",
    "_acl_create_entry",
    "_acl_free",
    "_acl_get_entry",
    "_acl_get_file",
    "_acl_get_flag_np",
    "_acl_get_flagset_np",
    "_acl_get_link_np",
    "_acl_get_perm_np",
    "_acl_get_permset",
    "_acl_get_qualifier",
    "_acl_get_tag_type",
    "_acl_init",
    "_acl_set_fd",
    "_acl_set_file",
    "_acl_set_link_np",
    "_acl_set_qualifier",
    "_acl_set_tag_type",
    "_audit_token_to_euid",
    "_bzero",
    "_calloc",
    "_chdir",
    "_chmod",
    "_chroot",
    "_clock_gettime",
    "_close",
    "_closedir",
    "_dirfd",
    "_dispatch_queue_create",
    "_dispatch_release",
    "_dispatch_semaphore_create",
    "_dispatch_semaphore_signal",
    "_dispatch_semaphore_wait",
    "_dispatch_time",
    "_dlsym",
    "_dup",
    "_dup2",
    "_execvp",
    "_exit",
    "_fchmod",
    "_fchown",
    "_fcntl",
    "_fdopendir",
    "_fork",
    "_free",
    "_freeaddrinfo",
    "_freeifaddrs",
    "_fstat",
    "_fstatat",
    "_gai_strerror",
    "_getaddrinfo",
    "_getcwd",
    "_getegid",
    "_getenv",
    "_geteuid",
    "_getgrgid_r",
    "_getgrnam_r",
    "_getifaddrs",
    "_getpwnam_r",
    "_getpwuid_r",
    "_ioctl",
    "_isatty",
    "_kevent",
    "_kill",
    "_killpg",
    "_kqueue",
    "_lchown",
    "_lseek",
    "_lstat",
    "_malloc",
    "_mbr_gid_to_uuid",
    "_mbr_uid_to_uuid",
    "_mbr_uuid_to_id",
    "_memcmp",
    "_memcpy",
    "_memmove",
    "_memset",
    "_mkdir",
    "_mkdirat",
    "_mmap",
    "_mprotect",
    "_munmap",
    "_nanosleep",
    "_open",
    "_openat",
    "_opendir",
    "_pause",
    "_pipe",
    "_posix_memalign",
    "_posix_spawn_file_actions_adddup2",
    "_posix_spawn_file_actions_destroy",
    "_posix_spawn_file_actions_init",
    "_posix_spawnattr_destroy",
    "_posix_spawnattr_init",
    "_posix_spawnattr_setflags",
    "_posix_spawnattr_setpgroup",
    "_posix_spawnattr_setsigdefault",
    "_posix_spawnp",
    "_pow",
    "_pthread_attr_destroy",
    "_pthread_attr_init",
    "_pthread_attr_setstacksize",
    "_pthread_cond_broadcast",
    "_pthread_cond_destroy",
    "_pthread_cond_signal",
    "_pthread_cond_timedwait_relative_np",
    "_pthread_cond_wait",
    "_pthread_create",
    "_pthread_detach",
    "_pthread_get_stackaddr_np",
    "_pthread_get_stacksize_np",
    "_pthread_join",
    "_pthread_mutex_destroy",
    "_pthread_mutex_init",
    "_pthread_mutex_lock",
    "_pthread_mutex_trylock",
    "_pthread_mutex_unlock",
    "_pthread_mutexattr_destroy",
    "_pthread_mutexattr_init",
    "_pthread_mutexattr_settype",
    "_pthread_self",
    "_pthread_setname_np",
    "_pthread_threadid_np",
    "_read",
    "_readdir",
    "_realloc",
    "_recv",
    "_rename",
    "_renameat",
    "_rewinddir",
    "_sched_yield",
    "_send",
    "_setgid",
    "_setgroups",
    "_setpgid",
    "_setsid",
    "_setuid",
    "_sigaction",
    "_sigaddset",
    "_sigaltstack",
    "_sigemptyset",
    "_signal",
    "_socketpair",
    "_stat",
    "_strerror_r",
    "_strlen",
    "_sysconf",
    "_unlink",
    "_unlinkat",
    "_waitpid",
    "_write",
    "_writev",
    "_xpc_connection_cancel",
    "_xpc_connection_create_mach_service",
    "_xpc_connection_resume",
    "_xpc_connection_send_barrier",
    "_xpc_connection_send_message",
    "_xpc_connection_set_event_handler",
    "_xpc_connection_set_peer_code_signing_requirement",
    "_xpc_connection_set_target_queue",
    "_xpc_data_get_bytes_ptr",
    "_xpc_data_get_length",
    "_xpc_dictionary_create_empty",
    "_xpc_dictionary_get_audit_token",
    "_xpc_dictionary_get_count",
    "_xpc_dictionary_get_value",
    "_xpc_dictionary_set_data",
    "_xpc_get_type",
    "_xpc_release",
    "_xpc_retain",
];

/// The `x86_64` link names of a few libSystem calls (`$INODE64`, `$NOCANCEL` variants and
/// `___bzero`); allowed only in an `x86_64` slice.
pub const X86_64_IMPORTS: &[&str] = &[
    "___bzero",
    "_close$NOCANCEL",
    "_fdopendir$INODE64",
    "_fstat$INODE64",
    "_fstatat$INODE64",
    "_lstat$INODE64",
    "_opendir$INODE64",
    "_readdir$INODE64",
    "_rewinddir$INODE64",
    "_stat$INODE64",
];

/// Imported only by the coverage runtime that `cargo llvm-cov` links into the Helper under
/// `make test` (stdio, `getpid`, `uname`, …); allowed only for [`Build::TestRun`], none of them
/// opens a socket.
pub const COVERAGE_RUNTIME_IMPORTS: &[&str] = &[
    "___assert_rtn",
    "___chkstk_darwin",
    "___snprintf_chk",
    "___stack_chk_fail",
    "___stack_chk_guard",
    "___stderrp",
    "___strncpy_chk",
    "_atexit",
    "_atoi",
    "_fclose",
    "_fdopen",
    "_feof",
    "_fflush",
    "_fileno",
    "_fopen",
    "_fprintf",
    "_fread",
    "_fseek",
    "_ftell",
    "_ftruncate",
    "_fwrite",
    "_getpagesize",
    "_getpid",
    "_setenv",
    "_strchr",
    "_strcmp",
    "_strdup",
    "_strerror",
    "_uname",
];

/// The install names of the libraries the Helper links.
pub const LIBRARIES: &[&str] = &[
    "/System/Library/Frameworks/Foundation.framework/Versions/C/Foundation",
    "/usr/lib/libSystem.B.dylib",
    "/usr/lib/libbsm.0.dylib",
    "/usr/lib/libiconv.2.dylib",
    "/usr/lib/libobjc.A.dylib",
];

/// Names that create a bindable socket, bind, listen, accept, make a raw system call or load a
/// library: the allow-lists above must never gain one (compared without the leading `_` and any
/// `$` variant suffix).
pub const NEVER_ALLOWED: &[&str] = &[
    "socket",
    "bind",
    "listen",
    "accept",
    "syscall",
    "__syscall",
    "dlopen",
    "launch_activate_socket",
    "nw_listener_create",
    "nw_listener_create_with_port",
    "CFSocketCreate",
    "CFSocketCreateWithNative",
    "CFSocketSetAddress",
];

/// The segments a Helper slice may hold (`otool -l`): any other segment is refused.
pub const SEGMENTS: &[&str] = &[
    "__DATA",
    "__DATA_CONST",
    "__LINKEDIT",
    "__PAGEZERO",
    "__TEXT",
];

/// The segment the coverage runtime adds under `make test`; allowed only for [`Build::TestRun`].
pub const COVERAGE_SEGMENTS: &[&str] = &["__LLVM_COV"];

/// The only segment that may be executable (`VM_PROT_EXECUTE` in its `maxprot` or `initprot`).
pub const EXECUTABLE_SEGMENT: &str = "__TEXT";

/// The sections the `__TEXT` segment may hold: a `__TEXT` section off the list (code placed with
/// `#[link_section]`, for one) is refused. Only [`CODE_SECTIONS`] are disassembled: code placed
/// in one of the others by `global_asm!`, an `asm!` section directive or a naked function's
/// `#[link_section]` (each needs `unsafe`) is not checked (task 030.02 Known limit 11).
pub const TEXT_SECTIONS: &[&str] = &[
    "__const",
    "__cstring",
    "__eh_frame",
    "__gcc_except_tab",
    "__stubs",
    "__text",
    "__unwind_info",
];

/// The `__TEXT` section the coverage runtime adds; allowed only for [`Build::TestRun`].
pub const COVERAGE_TEXT_SECTIONS: &[&str] = &["__init_offsets"];

/// The `__TEXT` sections that hold instructions, each disassembled
/// (`otool -v -s __TEXT <section>`) and scanned for a kernel-entry instruction; `__text` must be
/// present.
pub const CODE_SECTIONS: &[&str] = &["__stubs", "__text"];

/// The arm64 instructions that enter the kernel (or a hypervisor or monitor) from user code: a
/// slice holding one, with any operand, is refused.
pub const ARM64_KERNEL_ENTRY: &[&str] = &["hvc", "smc", "svc"];

/// The `x86_64` instructions that enter the kernel from user code: a slice holding one is refused.
pub const X86_64_KERNEL_ENTRY: &[&str] = &["syscall", "sysenter"];

/// The `int` vectors XNU serves as system calls on x86 (Unix, Mach, machine-dependent): `int`
/// with one of these is refused; other vectors raise an exception, not a system call.
pub const X86_64_INT_VECTORS: &[&str] = &["$0x80", "$0x81", "$0x82"];

/// The extra imports a slice of `arch` (as `lipo -archs` prints it) may hold: `arm64` none,
/// `x86_64` [`X86_64_IMPORTS`]; `None` for every other architecture (refused).
#[must_use]
pub fn arch_imports(arch: &str) -> Option<&'static [&'static str]> {
    match arch {
        "arm64" => Some(&[]),
        "x86_64" => Some(X86_64_IMPORTS),
        _ => None,
    }
}

/// Whether `name` passes in a slice whose architecture allows `arch_extra`, for `build`.
fn allowed(name: &str, arch_extra: &[&str], build: Build) -> bool {
    IMPORTS.contains(&name)
        || arch_extra.contains(&name)
        || (build == Build::TestRun && COVERAGE_RUNTIME_IMPORTS.contains(&name))
}

/// One line per violation in one slice's `nm -u -j` output (`nm`) and `otool -L` output
/// (`otool`), for a slice whose architecture allows `arch_extra`.
#[must_use]
pub fn violations(nm: &str, otool: &str, arch_extra: &[&str], build: Build) -> Vec<String> {
    let mut out = Vec::new();
    for line in nm.lines().filter(|l| !l.is_empty()) {
        if line.contains(char::is_whitespace) || line.contains(':') {
            out.push(format!("unparsed nm line {line:?}"));
        } else if !allowed(line, arch_extra, build) {
            out.push(format!("import {line} outside the allow-list"));
        }
    }
    let mut lines = otool.lines();
    match lines.next() {
        Some(header) if header.ends_with(':') && !header.starts_with(char::is_whitespace) => {}
        other => out.push(format!("unparsed otool header {other:?}")),
    }
    for line in lines {
        let name = line
            .strip_prefix('\t')
            .and_then(|l| l.strip_suffix(')'))
            .and_then(|l| l.split_once(" (compatibility version "))
            .map(|(name, _)| name);
        match name {
            Some(name) if LIBRARIES.contains(&name) => {}
            Some(name) => out.push(format!("library {name} outside the allow-list")),
            None => out.push(format!("unparsed otool line {line:?}")),
        }
    }
    out
}

/// What [`segment_violations`] reads from one slice's `otool -l` output.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Segments {
    /// One line per violation.
    pub violations: Vec<String>,
    /// The [`CODE_SECTIONS`] the slice holds, in `otool -l` order.
    pub code_sections: Vec<String>,
}

/// A `Load command` block's `cmd`, or a `Section` block, being read.
#[derive(Default)]
struct Block {
    cmd: Option<String>,
    section: bool,
    segname: Option<String>,
    sectname: Option<String>,
    maxprot: Option<u32>,
    initprot: Option<u32>,
    nsects: Option<usize>,
}

/// The `Load command` and `Section` blocks of `otool -l` lines (after the header); each
/// unparsed line pushes its violation onto `violations`.
fn parse_blocks<'a>(
    lines: impl Iterator<Item = &'a str>,
    violations: &mut Vec<String>,
) -> Vec<Block> {
    let mut blocks: Vec<Block> = Vec::new();
    for line in lines {
        let trimmed = line.trim();
        if let Some(n) = trimmed.strip_prefix("Load command ") {
            if n.parse::<u32>().is_err() {
                violations.push(format!("unparsed otool -l line {line:?}"));
            }
            blocks.push(Block::default());
            continue;
        }
        let Some(block) = blocks.last_mut() else {
            violations.push(format!("unparsed otool -l line {line:?}"));
            continue;
        };
        if trimmed == "Section" {
            if block.cmd.as_deref() == Some("LC_SEGMENT_64") || block.section {
                blocks.push(Block {
                    section: true,
                    ..Block::default()
                });
            } else {
                violations.push(format!("unparsed otool -l line {line:?}"));
            }
            continue;
        }
        let in_segment = block.section || block.cmd.as_deref() == Some("LC_SEGMENT_64");
        if block.cmd.is_some() && !in_segment {
            continue; // another load command's lines
        }
        let Some((key, value)) = trimmed.split_once(' ') else {
            violations.push(format!("unparsed otool -l line {line:?}"));
            continue;
        };
        let value = value.trim();
        let hex = |v: &str| {
            v.strip_prefix("0x")
                .and_then(|h| u32::from_str_radix(h, 16).ok())
        };
        match (block.section, key) {
            (false, "cmd") if block.cmd.is_none() => block.cmd = Some(value.to_owned()),
            (_, "segname") => block.segname = Some(value.to_owned()),
            (true, "sectname") => block.sectname = Some(value.to_owned()),
            (false, "maxprot") => block.maxprot = hex(value),
            (false, "initprot") => block.initprot = hex(value),
            (false, "nsects") => block.nsects = value.parse().ok(),
            (false, "cmdsize" | "vmaddr" | "vmsize" | "fileoff" | "filesize" | "flags")
            | (
                true,
                "addr" | "size" | "offset" | "align" | "reloff" | "nreloc" | "flags" | "reserved1"
                | "reserved2" | "reserved3",
            ) => {}
            _ => violations.push(format!("unparsed otool -l line {line:?}")),
        }
    }

    blocks
}

/// One slice's `otool -l` output checked against the closed segment and section lists for
/// `build`: every `LC_SEGMENT_64` segment is in [`SEGMENTS`] (and [`COVERAGE_SEGMENTS`] for
/// [`Build::TestRun`]), only [`EXECUTABLE_SEGMENT`] is executable, every `__TEXT` section is in
/// [`TEXT_SECTIONS`] (and [`COVERAGE_TEXT_SECTIONS`] for [`Build::TestRun`]) and `__text` is
/// present. Refused too: an `LC_SEGMENT` (32-bit) or other `LC_SEGMENT*` command, a segment or
/// section block missing a field or with an unparsed value, a section count other than
/// `nsects`, and a header line the parser does not recognise. Lines of other load commands are
/// not read (they map no memory).
#[must_use]
pub fn segment_violations(otool_l: &str, build: Build) -> Segments {
    let mut out = Segments::default();
    let mut lines = otool_l.lines();
    match lines.next() {
        Some(header) if header.ends_with(':') && !header.starts_with(char::is_whitespace) => {}
        other => out
            .violations
            .push(format!("unparsed otool -l header {other:?}")),
    }
    let test_run = build == Build::TestRun;
    let blocks = parse_blocks(lines, &mut out.violations);
    // The segment being read: (name, its `nsects` when parsed, sections seen).
    let mut segment: Option<(String, Option<usize>, usize)> = None;
    let close = |segment: &mut Option<(String, Option<usize>, usize)>, out: &mut Segments| {
        if let Some((name, Some(want), seen)) = segment.take()
            && want != seen
        {
            out.violations.push(format!(
                "segment {name}: {seen} sections where nsects is {want}"
            ));
        }
    };
    for block in &blocks {
        if block.section {
            let Some((name, _, seen)) = &mut segment else {
                out.violations
                    .push("section block outside a segment".to_owned());
                continue;
            };
            *seen += 1;
            let (Some(sect), Some(seg)) = (&block.sectname, &block.segname) else {
                out.violations
                    .push("section block without sectname or segname".to_owned());
                continue;
            };
            if seg != name {
                out.violations
                    .push(format!("section ({seg},{sect}) outside its segment"));
                continue;
            }
            if seg == EXECUTABLE_SEGMENT {
                if !(TEXT_SECTIONS.contains(&sect.as_str())
                    || (test_run && COVERAGE_TEXT_SECTIONS.contains(&sect.as_str())))
                {
                    out.violations
                        .push(format!("section ({seg},{sect}) outside the list"));
                }
                if CODE_SECTIONS.contains(&sect.as_str()) {
                    out.code_sections.push(sect.clone());
                }
            }
            continue;
        }
        close(&mut segment, &mut out);
        match block.cmd.as_deref() {
            Some("LC_SEGMENT_64") => {}
            Some(cmd) if cmd.starts_with("LC_SEGMENT") => {
                out.violations
                    .push(format!("load command {cmd} outside the list"));
                continue;
            }
            Some(_) => continue,
            None => {
                out.violations.push("load command without cmd".to_owned());
                continue;
            }
        }
        segment = Some((block.segname.clone().unwrap_or_default(), block.nsects, 0));
        let (Some(name), Some(maxprot), Some(initprot), Some(_)) =
            (&block.segname, block.maxprot, block.initprot, block.nsects)
        else {
            out.violations.push(format!(
                "segment block {:?} without segname, maxprot, initprot or nsects",
                block.segname
            ));
            continue;
        };
        if !(SEGMENTS.contains(&name.as_str())
            || (test_run && COVERAGE_SEGMENTS.contains(&name.as_str())))
        {
            out.violations
                .push(format!("segment {name} outside the list"));
        }
        if name != EXECUTABLE_SEGMENT && (maxprot | initprot) & 0x4 != 0 {
            out.violations.push(format!(
                "segment {name} is executable (maxprot {maxprot:#x}, initprot {initprot:#x})"
            ));
        }
    }
    close(&mut segment, &mut out);
    if !out.code_sections.iter().any(|s| s == "__text") {
        out.violations.push("no (__TEXT,__text) section".to_owned());
    }
    out
}

/// Whether the instruction text `insn` (mnemonic and operands, as `otool` prints them) enters
/// the kernel on `arch`: any whitespace- or comma-separated word in [`ARM64_KERNEL_ENTRY`]
/// (`arm64`) or [`X86_64_KERNEL_ENTRY`] (`x86_64`, so a prefixed form is caught), or on `x86_64` the
/// word `int` followed by one of [`X86_64_INT_VECTORS`]. Every other architecture: `true`.
#[must_use]
pub fn is_kernel_entry(arch: &str, insn: &str) -> bool {
    let words: Vec<&str> = insn
        .split(|c: char| c.is_whitespace() || c == ',')
        .filter(|w| !w.is_empty())
        .collect();
    match arch {
        "arm64" => words.iter().any(|w| ARM64_KERNEL_ENTRY.contains(w)),
        "x86_64" => {
            words.iter().any(|w| X86_64_KERNEL_ENTRY.contains(w))
                || words
                    .windows(2)
                    .any(|p| p[0] == "int" && X86_64_INT_VECTORS.contains(&p[1]))
        }
        _ => true,
    }
}

/// One line per violation in one slice's disassembly of `(__TEXT,<section>)`
/// (`otool -v -s __TEXT <section> -arch <arch>`): each kernel-entry instruction
/// ([`is_kernel_entry`]), a header the parser does not recognise, any line that is neither a
/// symbol label (ends in `:`, no tab) nor an instruction (16 hex digits, a tab, the
/// instruction), and a section with no instruction.
#[must_use]
pub fn instruction_violations(disassembly: &str, section: &str, arch: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut lines = disassembly.lines();
    match lines.next() {
        Some(header) if header.ends_with(':') && !header.starts_with(char::is_whitespace) => {}
        other => out.push(format!("unparsed otool -v -s header {other:?}")),
    }
    let title = format!("(__TEXT,{section}) section");
    match lines.next() {
        Some(t) if t == title || t.strip_prefix("Contents of ") == Some(title.as_str()) => {}
        other => out.push(format!("unparsed otool -v -s header {other:?}")),
    }
    let mut instructions = 0usize;
    for line in lines {
        let insn = line
            .split_once('\t')
            .filter(|(addr, _)| addr.len() == 16 && addr.bytes().all(|b| b.is_ascii_hexdigit()));
        match insn {
            Some((addr, insn)) if !insn.trim().is_empty() => {
                instructions += 1;
                if is_kernel_entry(arch, insn) {
                    let shown = insn.split_whitespace().collect::<Vec<_>>().join(" ");
                    out.push(format!(
                        "kernel-entry instruction {shown:?} in (__TEXT,{section}) at 0x{addr}"
                    ));
                }
            }
            _ if line.ends_with(':') && !line.contains('\t') && !line.trim().is_empty() => {}
            _ => out.push(format!("unparsed otool -v -s line {line:?}")),
        }
    }
    if instructions == 0 {
        out.push(format!("no instruction in (__TEXT,{section})"));
    }
    out
}

/// `tool flags path`'s stdout, or the violation line when it fails to run, exits non-zero, is
/// not UTF-8 or prints nothing.
fn run(tool: &str, flags: &[&str], path: &Path) -> Result<String, String> {
    let out = Command::new(tool)
        .args(flags)
        .arg(path)
        .output()
        .map_err(|e| format!("{tool} did not run: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "{tool} failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    let text = String::from_utf8(out.stdout).map_err(|_| format!("{tool} printed non-UTF-8"))?;
    if text.trim().is_empty() {
        return Err(format!("{tool} printed nothing"));
    }
    Ok(text)
}

/// One line per violation in every slice of the Mach-O file at `path` (each prefixed with the
/// slice's architecture); empty when every slice passes for `build`.
#[must_use]
pub fn file_violations(path: &Path, build: Build) -> Vec<String> {
    let archs = match run("/usr/bin/lipo", &["-archs"], path) {
        Ok(text) => text,
        Err(line) => return vec![line],
    };
    let mut out = Vec::new();
    for arch in archs.split_whitespace() {
        let Some(extra) = arch_imports(arch) else {
            out.push(format!(
                "{arch}: architecture outside the list (arm64, x86_64)"
            ));
            continue;
        };
        let nm = run("/usr/bin/nm", &["-u", "-j", "-arch", arch], path);
        let otool = run("/usr/bin/otool", &["-L", "-arch", arch], path);
        let (nm, otool) = match (nm, otool) {
            (Ok(nm), Ok(otool)) => (nm, otool),
            (nm, otool) => {
                out.extend(
                    nm.err()
                        .into_iter()
                        .chain(otool.err())
                        .map(|l| format!("{arch}: {l}")),
                );
                continue;
            }
        };
        if !nm.lines().any(|l| l == HELPER_IDENTITY) {
            out.push(format!(
                "{arch}: not the Helper (no {HELPER_IDENTITY} import)"
            ));
        }
        out.extend(
            violations(&nm, &otool, extra, build)
                .into_iter()
                .map(|l| format!("{arch}: {l}")),
        );
        let segments = match run("/usr/bin/otool", &["-l", "-arch", arch], path) {
            Ok(text) => segment_violations(&text, build),
            Err(line) => {
                out.push(format!("{arch}: {line}"));
                continue;
            }
        };
        out.extend(segments.violations.iter().map(|l| format!("{arch}: {l}")));
        for section in &segments.code_sections {
            match run(
                "/usr/bin/otool",
                &["-v", "-s", "__TEXT", section, "-arch", arch],
                path,
            ) {
                Ok(text) => out.extend(
                    instruction_violations(&text, section, arch)
                        .into_iter()
                        .map(|l| format!("{arch}: {l}")),
                ),
                Err(line) => out.push(format!("{arch}: {line}")),
            }
        }
    }
    out
}
