//! G5 (task 030.02) on the Helper binary of this test run, and the closed lists' own rows. The
//! lists and the per-slice check live in `ocui_test_support::helper_imports` (one copy):
//! [`file_violations`] reads `lipo -archs`, then `nm -u -j -arch`, `otool -L -arch`, `otool -l
//! -arch` and the disassembly of `__TEXT,__text` and `__TEXT,__stubs` of each slice, and refuses
//! any import, library, segment or `__TEXT` section off the lists, a kernel-entry instruction in
//! those two sections, any architecture other than `arm64` and `x86_64`, any line the parser does
//! not recognise and a failing tool (rows in `crates/test-support/tests/helper_imports.rs`).
//!
//! Checked here: the host-architecture `helper` that cargo builds for this test run (debug, or
//! coverage-instrumented under `make test`, which allows the coverage runtime's imports). The
//! shipped build is checked by `scripts/helper-imports.sh` (`make helper-imports`, a `make check`
//! step, and `make bundle`): the release Helper of both architectures, coverage runtime refused;
//! its rows are in `crates/test-support/tests/helper_imports.rs`. Not checked (task 030.02 Known
//! limit 11): programs the Helper spawns, a symbol looked up at run time through the listed
//! `dlsym` (std's weak-symbol lookups; a call from Helper code needs `unsafe`, which the Helper
//! refuses outside `platform/xpc.rs`), instruction bytes held as data and run (needs `unsafe`
//! too), and sockets the linked system libraries open inside their own code. `socketpair` is listed (an unnamed connected pair, used by std and tokio); it cannot
//! listen without `listen`.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code: a failed unwrap is a failed test"
)]

use std::path::Path;

use ocui_test_support::helper_imports::{
    Build, COVERAGE_RUNTIME_IMPORTS, IMPORTS, LIBRARIES, NEVER_ALLOWED, X86_64_IMPORTS,
    arch_imports, file_violations, violations,
};

/// The `lipo -archs` name of this test run's architecture.
const HOST_ARCH: &str = if cfg!(target_arch = "x86_64") {
    "x86_64"
} else {
    "arm64"
};

/// G5 (T5a): the Helper cargo built for this run imports and links only the listed names, and
/// holds the Helper's identity import.
#[test]
fn helper_binary_imports_only_listed_symbols() {
    let helper = Path::new(env!("CARGO_BIN_EXE_helper"));
    assert_eq!(
        file_violations(helper, Build::TestRun),
        Vec::<String>::new()
    );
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

/// G5 red row (T5b; security review r1, finding 1: std TCP, std UDP and tokio TCP listeners
/// passed the clippy lint): a binary that links those shapes and a Unix listener (this test's own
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
    let found = file_violations(&exe, Build::TestRun);
    for symbol in ["_socket", "_bind", "_listen"] {
        let line = format!("{HOST_ARCH}: import {symbol} outside the allow-list");
        assert!(found.contains(&line), "{line} missing: {found:?}");
    }
}

/// G5's lists (T5c): every listed name passes (the `x86_64` names only in an `x86_64` slice, the
/// coverage runtime's only for [`Build::TestRun`]); every listed library passes.
#[test]
fn listed_names_table() {
    const LIBSYSTEM: &str =
        "\t/usr/lib/libSystem.B.dylib (compatibility version 1.0.0, current version 1356.0.0)";
    let otool_ok = format!("/x/helper:\n{LIBSYSTEM}\n");
    let none = Vec::<String>::new();
    let refused = |name: &str| vec![format!("import {name} outside the allow-list")];
    for build in [Build::Shipped, Build::TestRun] {
        for extra in [&[][..], X86_64_IMPORTS] {
            for name in IMPORTS {
                assert_eq!(violations(name, &otool_ok, extra, build), none, "{name}");
            }
        }
        for name in X86_64_IMPORTS {
            assert_eq!(violations(name, &otool_ok, X86_64_IMPORTS, build), none);
            assert_eq!(violations(name, &otool_ok, &[], build), refused(name));
        }
        for name in COVERAGE_RUNTIME_IMPORTS {
            let want = if build == Build::TestRun {
                none.clone()
            } else {
                refused(name)
            };
            assert_eq!(violations(name, &otool_ok, &[], build), want, "{name}");
        }
    }
    for lib in LIBRARIES {
        let otool =
            format!("/x/helper:\n\t{lib} (compatibility version 1.0.0, current version 1.0.0)\n");
        assert_eq!(
            violations("_free", &otool, &[], Build::Shipped),
            none,
            "{lib}"
        );
    }
}

/// G5's parser and default branch (T5c): each socket or listener entry, a `$` variant, a
/// test-defined name and every unparsed line is refused with its own line, in both builds and
/// both architecture lists.
#[test]
fn violations_table() {
    const LIBSYSTEM: &str =
        "\t/usr/lib/libSystem.B.dylib (compatibility version 1.0.0, current version 1356.0.0)";
    let otool_ok = format!("/x/helper:\n{LIBSYSTEM}\n");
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
    for build in [Build::Shipped, Build::TestRun] {
        for extra in [&[][..], X86_64_IMPORTS] {
            for (nm, want) in nm_rows {
                assert_eq!(violations(nm, &otool_ok, extra, build), [*want], "{nm}");
            }
        }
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
        assert_eq!(
            violations("_free", otool, &[], Build::Shipped),
            [*want],
            "{otool}"
        );
    }
}

/// G5's architecture list (T5c): only `arm64` and `x86_64` slices have a list; every other
/// architecture, an empty name and one defined here have none (refused by `file_violations`).
#[test]
fn arch_list_table() {
    assert_eq!(arch_imports("arm64"), Some(&[][..]));
    assert_eq!(arch_imports("x86_64"), Some(X86_64_IMPORTS));
    for arch in [
        "arm64e",
        "x86_64h",
        "i386",
        "arm64_32",
        "",
        "zz_test_defined_arch",
    ] {
        assert_eq!(arch_imports(arch), None, "{arch}");
    }
}

/// G5 (T5d): the allow-lists hold none of [`NEVER_ALLOWED`], so widening them to one fails here
/// as well as in review; the four lists are sorted (one place per name).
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
