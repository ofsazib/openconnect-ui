//! G5 (task 030.02): the Helper binary imports only the symbols in [`IMPORTS`],
//! [`COVERAGE_RUNTIME_IMPORTS`] and (on `x86_64`) [`X86_64_IMPORTS`] and links only the
//! libraries in [`LIBRARIES`] (closed lists, parsed from `nm -u -j` and `otool -L`; any other
//! name, and any line the parser does not recognise, is a violation). A listening socket of any API (std, tokio, nix, another crate, C
//! code) needs libSystem's `socket` and `bind` or `listen`, or a framework listener (Network,
//! `CFSocket`, launchd socket activation); none of these is listed, so a change that adds one
//! fails here. A toolchain or dependency update that changes the imports fails here too: review
//! each new name before adding it; [`allow_lists_hold_no_socket_entry`] refuses the names in
//! [`NEVER_ALLOWED`].
//!
//! Checked: the host-architecture `helper` that cargo builds for this test run (debug, release
//! with `--release`, coverage-instrumented under `make test`). Not checked (task 030.02 Known
//! limit 11): the other architecture's slice of a universal build, programs the Helper spawns,
//! a symbol looked up at run time through the listed `dlsym` (std's weak-symbol lookups; a call
//! from Helper code needs `unsafe`, which the Helper refuses outside `platform/xpc.rs`), and
//! sockets the linked system libraries open inside their own code. `socketpair` is listed (an
//! unnamed connected pair, used by std and tokio); it cannot listen without `listen`.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code: a failed unwrap is a failed test"
)]

use std::path::Path;
use std::process::Command;

/// Every symbol the Helper imports today on Apple silicon (debug and release builds import the
/// same set); an `x86_64` build imports these with [`X86_64_IMPORTS`] in place of some.
const IMPORTS: &[&str] = &[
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
    "_fork",
    "_free",
    "_freeaddrinfo",
    "_freeifaddrs",
    "_fstat",
    "_gai_strerror",
    "_getaddrinfo",
    "_getcwd",
    "_getenv",
    "_geteuid",
    "_getgrgid_r",
    "_getifaddrs",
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
    "_mbr_uuid_to_id",
    "_memcmp",
    "_memcpy",
    "_memmove",
    "_memset",
    "_mkdir",
    "_mmap",
    "_mprotect",
    "_munmap",
    "_nanosleep",
    "_open",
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
/// `___bzero`); allowed only when this test runs on `x86_64`.
const X86_64_IMPORTS: &[&str] = &[
    "___bzero",
    "_close$NOCANCEL",
    "_fstat$INODE64",
    "_lstat$INODE64",
    "_opendir$INODE64",
    "_readdir$INODE64",
    "_stat$INODE64",
];

/// Imported only by the coverage runtime that `cargo llvm-cov` links into the Helper under
/// `make test` (stdio, `getpid`, `uname`, …); allowed in every build, none of them opens a socket.
const COVERAGE_RUNTIME_IMPORTS: &[&str] = &[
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
const LIBRARIES: &[&str] = &[
    "/System/Library/Frameworks/Foundation.framework/Versions/C/Foundation",
    "/usr/lib/libSystem.B.dylib",
    "/usr/lib/libbsm.0.dylib",
    "/usr/lib/libiconv.2.dylib",
    "/usr/lib/libobjc.A.dylib",
];

/// Names that create a bindable socket, bind, listen, accept, make a raw system call or load a
/// library: the allow-lists above must never gain one (compared without the leading `_` and any
/// `$` variant suffix).
const NEVER_ALLOWED: &[&str] = &[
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

/// Whether `name` is on this architecture's import allow-list.
fn allowed(name: &str) -> bool {
    IMPORTS.contains(&name)
        || COVERAGE_RUNTIME_IMPORTS.contains(&name)
        || (cfg!(target_arch = "x86_64") && X86_64_IMPORTS.contains(&name))
}

/// One line per violation in `nm -u -j` output (`nm`) and `otool -L` output (`otool`).
fn violations(nm: &str, otool: &str) -> Vec<String> {
    let mut out = Vec::new();
    for line in nm.lines().filter(|l| !l.is_empty()) {
        if line.contains(char::is_whitespace) || line.contains(':') {
            out.push(format!("unparsed nm line {line:?}"));
        } else if !allowed(line) {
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

/// `tool`'s stdout for `path`; a tool that fails or prints nothing fails the test.
fn run(tool: &str, flags: &[&str], path: &Path) -> String {
    let out = Command::new(tool).args(flags).arg(path).output().unwrap();
    assert!(
        out.status.success(),
        "{tool}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let text = String::from_utf8(out.stdout).unwrap();
    assert!(!text.trim().is_empty(), "{tool} printed nothing");
    text
}

fn nm(path: &Path) -> String {
    run("/usr/bin/nm", &["-u", "-j"], path)
}

fn otool(path: &Path) -> String {
    run("/usr/bin/otool", &["-L"], path)
}

/// G5: the Helper cargo built for this run imports and links only the listed names.
#[test]
fn helper_binary_imports_only_listed_symbols() {
    let helper = Path::new(env!("CARGO_BIN_EXE_helper"));
    let imports = nm(helper);
    assert!(
        imports
            .lines()
            .any(|l| l == "_xpc_connection_create_mach_service"),
        "not the Helper: {imports}"
    );
    assert_eq!(violations(&imports, &otool(helper)), Vec::<String>::new());
}

fn std_tcp_listen() {
    let _ = std::net::TcpListener::bind("127.0.0.1:0");
}

fn std_udp_bind() {
    let _ = std::net::UdpSocket::bind("127.0.0.1:0");
}

fn tokio_tcp_listen() {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_io()
        .build()
        .unwrap();
    let _ = rt.block_on(tokio::net::TcpListener::bind("127.0.0.1:0"));
}

fn unix_listen() {
    ocui_test_support::plant_socket_file(Path::new("/nonexistent/zz"));
}

/// G5 red row (security review r1, finding 1: std TCP, std UDP and tokio TCP listeners passed
/// the clippy lint): a binary that links those shapes and a Unix listener (this test's own
/// executable; the functions are linked through `black_box`, never called) is refused, naming
/// `_socket`, `_bind` and `_listen`.
#[test]
fn a_binary_with_a_listening_socket_is_refused() {
    for f in [std_tcp_listen, std_udp_bind, tokio_tcp_listen, unix_listen] {
        std::hint::black_box(f as fn());
    }
    // The path whose imports this test reads (its own executable), not a security decision.
    // nosemgrep: rust.lang.security.current-exe.current-exe
    let exe = std::env::current_exe().unwrap();
    let found = violations(&nm(&exe), &otool(&exe));
    for symbol in ["_socket", "_bind", "_listen"] {
        let line = format!("import {symbol} outside the allow-list");
        assert!(found.contains(&line), "{line} missing: {found:?}");
    }
}

/// G5's parser and default branch: every listed name passes (the `x86_64` names only on
/// `x86_64`); each socket or listener entry, a `$` variant, a test-defined name and every
/// unparsed line is refused with its own line.
#[test]
fn violations_table() {
    const LIBSYSTEM: &str =
        "\t/usr/lib/libSystem.B.dylib (compatibility version 1.0.0, current version 1356.0.0)";
    let otool_ok = format!("/x/helper:\n{LIBSYSTEM}\n");
    for name in IMPORTS.iter().chain(COVERAGE_RUNTIME_IMPORTS) {
        assert_eq!(violations(name, &otool_ok), Vec::<String>::new(), "{name}");
    }
    for lib in LIBRARIES {
        let otool =
            format!("/x/helper:\n\t{lib} (compatibility version 1.0.0, current version 1.0.0)\n");
        assert_eq!(violations("_free", &otool), Vec::<String>::new(), "{lib}");
    }
    for name in X86_64_IMPORTS {
        let want: &[String] = if cfg!(target_arch = "x86_64") {
            &[]
        } else {
            &[format!("import {name} outside the allow-list")]
        };
        assert_eq!(violations(name, &otool_ok), want, "{name}");
    }
    let nm_rows: &[(&str, &str)] = &[
        ("_socket", "import _socket outside the allow-list"),
        ("_bind", "import _bind outside the allow-list"),
        (
            "_bind$UNIX2003",
            "import _bind$UNIX2003 outside the allow-list",
        ),
        ("_listen", "import _listen outside the allow-list"),
        (
            "_accept$NOCANCEL",
            "import _accept$NOCANCEL outside the allow-list",
        ),
        ("_syscall", "import _syscall outside the allow-list"),
        ("_dlopen", "import _dlopen outside the allow-list"),
        (
            "_launch_activate_socket",
            "import _launch_activate_socket outside the allow-list",
        ),
        (
            "_nw_listener_create",
            "import _nw_listener_create outside the allow-list",
        ),
        (
            "_CFSocketCreate",
            "import _CFSocketCreate outside the allow-list",
        ),
        (
            "_zz_test_defined_symbol",
            "import _zz_test_defined_symbol outside the allow-list",
        ),
        ("_free _socket", "unparsed nm line \"_free _socket\""),
        (
            "x: (for architecture arm64)",
            "unparsed nm line \"x: (for architecture arm64)\"",
        ),
    ];
    for (nm, want) in nm_rows {
        assert_eq!(violations(nm, &otool_ok), [*want], "{nm}");
    }
    let otool_rows: &[(&str, &str)] = &[
        (
            "/x/helper:\n\t/System/Library/Frameworks/Network.framework/Versions/A/Network (compatibility version 1.0.0, current version 1.0.0)",
            "library /System/Library/Frameworks/Network.framework/Versions/A/Network outside the allow-list",
        ),
        (
            "/x/helper:\n\t/zz/test-defined.dylib (compatibility version 1.0.0, current version 1.0.0)",
            "library /zz/test-defined.dylib outside the allow-list",
        ),
        (
            "/x/helper:\n\t/usr/lib/libSystem.B.dylib",
            "unparsed otool line \"\\t/usr/lib/libSystem.B.dylib\"",
        ),
        (
            "/x/helper:\n/usr/lib/libSystem.B.dylib (compatibility version 1.0.0, current version 1.0.0)",
            "unparsed otool line \"/usr/lib/libSystem.B.dylib (compatibility version 1.0.0, current version 1.0.0)\"",
        ),
        ("/x/helper", "unparsed otool header Some(\"/x/helper\")"),
        ("", "unparsed otool header None"),
    ];
    for (otool, want) in otool_rows {
        assert_eq!(violations("_free", otool), [*want], "{otool}");
    }
}

/// G5: the allow-lists hold none of [`NEVER_ALLOWED`], so widening them to one fails here as
/// well as in review; the four lists are sorted (one place per name).
#[test]
fn allow_lists_hold_no_socket_entry() {
    for name in IMPORTS
        .iter()
        .chain(COVERAGE_RUNTIME_IMPORTS)
        .chain(X86_64_IMPORTS)
    {
        let base = name.strip_prefix('_').unwrap_or(name);
        let base = base.split('$').next().unwrap();
        assert!(!NEVER_ALLOWED.contains(&base), "{name}");
    }
    let sorted = |list: &[&str]| list.windows(2).all(|w| w[0] < w[1]);
    assert!(sorted(IMPORTS) && sorted(COVERAGE_RUNTIME_IMPORTS) && sorted(LIBRARIES));
    assert!(sorted(X86_64_IMPORTS));
}
