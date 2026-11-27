//! `packaging/vpnc-wrapper.sh` (task 025, T20–T26): each test copies the wrapper into a temp
//! dir as `x.vpnc-wrapper` (0755) beside a fake `x.vpnc-script` that writes its arguments (one
//! per line) to `<dir>/argv` and `/usr/bin/env` to `<dir>/env`, then runs the wrapper with an
//! empty environment plus the case's variables, under each [`Shell`]: `/bin/sh -c` (how
//! openconnect runs `--script`, the wrapper's `#!/bin/sh` line picking the shell) and
//! `/bin/dash` (a strict POSIX shell).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code: a failed unwrap is a failed test"
)]

use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use tempfile::TempDir;

const FIXED_PATH: &str = "/usr/bin:/bin:/usr/sbin:/sbin";

const FAKE_SCRIPT: &str = r#"#!/bin/sh
d=${0%/*}
: > "$d/argv"
for a in "$@"; do printf '%s\n' "$a" >> "$d/argv"; done
/usr/bin/env > "$d/env"
"#;

fn wrapper_source() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packaging/vpnc-wrapper.sh")
}

#[derive(Debug, Clone, Copy)]
enum Shell {
    /// `/bin/sh -c '<wrapper> "$@"' sh <args>`: the kernel runs the wrapper's `#!/bin/sh`.
    ShC,
    /// `/bin/dash <wrapper> <args>`.
    Dash,
}

const SHELLS: [Shell; 2] = [Shell::ShC, Shell::Dash];

struct Dir {
    tmp: TempDir,
    wrapper: PathBuf,
}

/// What the fake vpnc-script saw.
#[derive(Debug)]
struct Seen {
    argv: Vec<String>,
    env: BTreeMap<String, String>,
}

impl Seen {
    /// The variables whose name starts with `prefix`.
    fn with(&self, prefix: &str) -> BTreeMap<String, String> {
        self.env
            .iter()
            .filter(|(k, _)| k.starts_with(prefix))
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect()
    }
}

fn write_exec(path: &Path, body: &[u8]) {
    fs::write(path, body).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}

impl Dir {
    fn new() -> Self {
        Self::named("x.vpnc-wrapper", "x.vpnc-script")
    }

    fn named(wrapper: &str, script: &str) -> Self {
        let tmp = tempfile::tempdir().unwrap();
        let w = tmp.path().join(wrapper);
        if let Some(parent) = w.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        write_exec(&w, &fs::read(wrapper_source()).unwrap());
        write_exec(&tmp.path().join(script), FAKE_SCRIPT.as_bytes());
        Self { tmp, wrapper: w }
    }

    fn path(&self, name: &str) -> PathBuf {
        self.tmp.path().join(name)
    }

    fn run_as(&self, shell: Shell, program: &str, env: &[(&str, &str)], args: &[&str]) -> Output {
        let mut cmd = match shell {
            Shell::ShC => {
                let mut c = Command::new("/bin/sh");
                c.arg("-c").arg(format!("{program} \"$@\"")).arg("sh");
                c
            }
            Shell::Dash => {
                let mut c = Command::new("/bin/dash");
                c.arg(program);
                c
            }
        };
        cmd.args(args)
            .env_clear()
            .env("PATH", FIXED_PATH)
            .current_dir(self.tmp.path());
        for (k, v) in env {
            cmd.env(k, v);
        }
        cmd.output().unwrap()
    }

    fn run(&self, shell: Shell, env: &[(&str, &str)], args: &[&str]) -> Output {
        self.run_as(shell, self.wrapper.to_str().unwrap(), env, args)
    }

    /// The fake's record, when it ran.
    fn seen(&self) -> Option<Seen> {
        let env = fs::read_to_string(self.path("env")).ok()?;
        let argv = fs::read_to_string(self.path("argv")).unwrap();
        Some(Seen {
            argv: argv.lines().map(str::to_owned).collect(),
            env: env
                .lines()
                .filter_map(|l| l.split_once('='))
                .map(|(k, v)| (k.to_owned(), v.to_owned()))
                .collect(),
        })
    }
}

fn map(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
    pairs
        .iter()
        .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
        .collect()
}

/// Runs `env` under each shell in a fresh dir and returns what the fake saw (it must run).
fn ran(env: &[(&str, &str)], args: &[&str]) -> Vec<(Shell, Seen)> {
    SHELLS
        .iter()
        .map(|&shell| {
            let d = Dir::new();
            let out = d.run(shell, env, args);
            assert!(
                out.status.success(),
                "{shell:?}: {:?} {}",
                out.status,
                String::from_utf8_lossy(&out.stderr)
            );
            (
                shell,
                d.seen()
                    .unwrap_or_else(|| panic!("{shell:?}: the fake did not run")),
            )
        })
        .collect()
}

/// The server's split list of `n` IPv4 entries, with openconnect's six suffixes.
fn server_split(n: usize) -> Vec<(String, String)> {
    let mut v = vec![("CISCO_SPLIT_INC".to_owned(), n.to_string())];
    for i in 0..n {
        for (f, val) in [
            ("ADDR", format!("198.51.{i}.0")),
            ("MASK", "255.255.255.0".to_owned()),
            ("MASKLEN", "24".to_owned()),
            ("PROTOCOL", "0".to_owned()),
            ("SPORT", "0".to_owned()),
            ("DPORT", "0".to_owned()),
        ] {
            v.push((format!("CISCO_SPLIT_INC_{i}_{f}"), val));
        }
    }
    v
}

fn refs(v: &[(String, String)]) -> Vec<(&str, &str)> {
    v.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect()
}

/// T20 (AC5, §13): `only` replaces the server's list with exactly the include then extra
/// entries, keeps the arguments and `reason`, removes `OCUI_*` and fixes `PATH`.
#[test]
fn only_mode_sets_exactly_the_lists() {
    let mut env = server_split(5);
    for (k, v) in [
        ("reason", "connect"),
        ("INTERNAL_IP4_ADDRESS", "10.9.9.9"),
        ("OCUI_ROUTING_MODE", "only"),
        ("OCUI_DNS_MODE", "server"),
        ("OCUI_INCLUDE_0", "10.0.0.0/8"),
        ("OCUI_INCLUDE_1", "192.168.1.0/24"),
        ("OCUI_EXTRA_0", "172.16.0.0/12"),
    ] {
        env.push((k.to_owned(), v.to_owned()));
    }
    for (shell, seen) in ran(&refs(&env), &["a b", "c"]) {
        assert_eq!(
            seen.with("CISCO_SPLIT_INC"),
            map(&[
                ("CISCO_SPLIT_INC", "3"),
                ("CISCO_SPLIT_INC_0_ADDR", "10.0.0.0"),
                ("CISCO_SPLIT_INC_0_MASK", "255.0.0.0"),
                ("CISCO_SPLIT_INC_0_MASKLEN", "8"),
                ("CISCO_SPLIT_INC_1_ADDR", "192.168.1.0"),
                ("CISCO_SPLIT_INC_1_MASK", "255.255.255.0"),
                ("CISCO_SPLIT_INC_1_MASKLEN", "24"),
                ("CISCO_SPLIT_INC_2_ADDR", "172.16.0.0"),
                ("CISCO_SPLIT_INC_2_MASK", "255.240.0.0"),
                ("CISCO_SPLIT_INC_2_MASKLEN", "12"),
            ]),
            "{shell:?}"
        );
        assert!(seen.with("OCUI_").is_empty(), "{shell:?}");
        assert!(seen.with("CISCO_IPV6").is_empty(), "{shell:?}");
        assert_eq!(seen.env["PATH"], FIXED_PATH, "{shell:?}");
        assert_eq!(seen.env["reason"], "connect", "{shell:?}");
        assert_eq!(seen.env["INTERNAL_IP4_ADDRESS"], "10.9.9.9", "{shell:?}");
        assert_eq!(seen.argv, ["a b", "c"], "{shell:?}");
    }
}

/// T20a (plan fix F1): a list shorter than 64 ends at its first absent index; the wrapper runs
/// vpnc-script with no `OCUI_INCLUDE_*` at all, and with two.
#[test]
fn absent_indices_are_the_list_end() {
    for (shell, seen) in ran(
        &[("OCUI_ROUTING_MODE", "server"), ("OCUI_DNS_MODE", "server")],
        &[],
    ) {
        assert!(seen.with("CISCO").is_empty(), "{shell:?}");
        assert!(seen.argv.is_empty(), "{shell:?}");
    }
    let env = [
        ("OCUI_ROUTING_MODE", "only"),
        ("OCUI_DNS_MODE", "server"),
        ("OCUI_INCLUDE_0", "10.0.0.0/8"),
        ("OCUI_INCLUDE_1", "10.1.0.0/16"),
    ];
    for (shell, seen) in ran(&env, &[]) {
        assert_eq!(seen.env["CISCO_SPLIT_INC"], "2", "{shell:?}");
    }
    // 64 entries: the last allowed index passes.
    let many: Vec<(String, String)> = (0..64)
        .map(|i| (format!("OCUI_EXTRA_{i}"), format!("10.{i}.0.0/16")))
        .chain([
            ("OCUI_ROUTING_MODE".to_owned(), "server".to_owned()),
            ("OCUI_DNS_MODE".to_owned(), "server".to_owned()),
            ("CISCO_SPLIT_INC".to_owned(), "0".to_owned()),
        ])
        .collect();
    for (shell, seen) in ran(&refs(&many), &[]) {
        assert_eq!(seen.env["CISCO_SPLIT_INC"], "64", "{shell:?}");
        assert_eq!(
            seen.env["CISCO_SPLIT_INC_63_ADDR"], "10.63.0.0",
            "{shell:?}"
        );
    }
}

/// T21 (AC5, §8 server + extra): extras are appended to a server split list; a full tunnel and
/// no extras leave the server's variables as they were.
#[test]
fn server_mode_appends_extras_to_a_split_list_only() {
    let mut env = server_split(2);
    env.push(("OCUI_ROUTING_MODE".into(), "server".into()));
    env.push(("OCUI_DNS_MODE".into(), "server".into()));
    env.push(("OCUI_EXTRA_0".into(), "10.0.0.0/8".into()));
    env.push(("OCUI_EXTRA_1".into(), "8.8.8.8/32".into()));
    for (shell, seen) in ran(&refs(&env), &[]) {
        let mut want: BTreeMap<String, String> = server_split(2).into_iter().collect();
        want.insert("CISCO_SPLIT_INC".into(), "4".into());
        for (k, v) in [
            ("CISCO_SPLIT_INC_2_ADDR", "10.0.0.0"),
            ("CISCO_SPLIT_INC_2_MASK", "255.0.0.0"),
            ("CISCO_SPLIT_INC_2_MASKLEN", "8"),
            ("CISCO_SPLIT_INC_3_ADDR", "8.8.8.8"),
            ("CISCO_SPLIT_INC_3_MASK", "255.255.255.255"),
            ("CISCO_SPLIT_INC_3_MASKLEN", "32"),
        ] {
            want.insert(k.into(), v.into());
        }
        assert_eq!(seen.with("CISCO_SPLIT_INC"), want, "{shell:?}");
    }
    // A full tunnel (no CISCO_SPLIT_INC): nothing added.
    let env = [
        ("OCUI_ROUTING_MODE", "server"),
        ("OCUI_DNS_MODE", "server"),
        ("OCUI_EXTRA_0", "10.0.0.0/8"),
        ("INTERNAL_IP4_ADDRESS", "10.9.9.9"),
    ];
    for (shell, seen) in ran(&env, &[]) {
        assert!(seen.with("CISCO").is_empty(), "{shell:?}");
    }
    // No extras: the server's list unchanged.
    let mut env = server_split(2);
    env.push(("OCUI_ROUTING_MODE".into(), "server".into()));
    env.push(("OCUI_DNS_MODE".into(), "server".into()));
    for (shell, seen) in ran(&refs(&env), &[]) {
        assert_eq!(
            seen.with("CISCO"),
            server_split(2).into_iter().collect::<BTreeMap<_, _>>(),
            "{shell:?}"
        );
    }
}

const V6: &str = "2001:0db8:0000:0000:0000:0000:0000:0000/32";

/// T22 (§8 IPv6 without IPv6, AC5 IPv6): IPv6 entries are set only with gateway IPv6.
#[test]
fn ipv6_entries_only_with_gateway_ipv6() {
    let base = [
        ("OCUI_ROUTING_MODE", "only"),
        ("OCUI_DNS_MODE", "server"),
        ("OCUI_INCLUDE_0", "10.0.0.0/8"),
        ("OCUI_INCLUDE_1", V6),
    ];
    let with6: Vec<(&str, &str)> = base
        .iter()
        .copied()
        .chain([("INTERNAL_IP6_ADDRESS", "fd00::5")])
        .collect();
    for (shell, seen) in ran(&with6, &[]) {
        assert_eq!(
            seen.with("CISCO_IPV6"),
            map(&[
                ("CISCO_IPV6_SPLIT_INC", "1"),
                (
                    "CISCO_IPV6_SPLIT_INC_0_ADDR",
                    "2001:0db8:0000:0000:0000:0000:0000:0000"
                ),
                ("CISCO_IPV6_SPLIT_INC_0_MASKLEN", "32"),
            ]),
            "{shell:?}"
        );
        assert_eq!(seen.env["CISCO_SPLIT_INC"], "1", "{shell:?}");
    }
    for (shell, seen) in ran(&base, &[]) {
        assert!(seen.with("CISCO_IPV6").is_empty(), "{shell:?}");
    }
    // Only IPv6 includes, IPv4-only gateway: no IPv4 route (count 0) and no IPv6 variable.
    let env = [
        ("OCUI_ROUTING_MODE", "only"),
        ("OCUI_DNS_MODE", "server"),
        ("OCUI_INCLUDE_0", V6),
    ];
    for (shell, seen) in ran(&env, &[]) {
        assert_eq!(
            seen.with("CISCO"),
            map(&[("CISCO_SPLIT_INC", "0")]),
            "{shell:?}"
        );
    }
}

/// T22a (plan fix F2): `only` with IPv4 entries only on an IPv6 gateway sets
/// `CISCO_IPV6_SPLIT_INC=0` and drops the server's IPv6 entries, so vpnc-script adds no IPv6
/// default route; without gateway IPv6 every IPv6 split variable is gone.
#[test]
fn only_mode_with_gateway_ipv6_and_no_ipv6_entry() {
    let server6 = [
        ("CISCO_IPV6_SPLIT_INC", "2"),
        ("CISCO_IPV6_SPLIT_INC_0_ADDR", "2001:db8:1::"),
        ("CISCO_IPV6_SPLIT_INC_0_MASKLEN", "48"),
        ("CISCO_IPV6_SPLIT_INC_1_ADDR", "2001:db8:2::"),
        ("CISCO_IPV6_SPLIT_INC_1_MASKLEN", "48"),
        ("OCUI_ROUTING_MODE", "only"),
        ("OCUI_DNS_MODE", "server"),
        ("OCUI_INCLUDE_0", "10.0.0.0/8"),
    ];
    for gateway in [
        Some(("INTERNAL_IP6_ADDRESS", "fd00::5")),
        Some(("INTERNAL_IP6_NETMASK", "fd00::/64")),
        None,
    ] {
        let env: Vec<(&str, &str)> = server6.iter().copied().chain(gateway).collect();
        for (shell, seen) in ran(&env, &[]) {
            let want = if gateway.is_some() {
                map(&[("CISCO_IPV6_SPLIT_INC", "0")])
            } else {
                BTreeMap::new()
            };
            assert_eq!(seen.with("CISCO_IPV6"), want, "{shell:?} {gateway:?}");
        }
    }
}

/// T23, T23a (AC6, §13 invalid → non-zero, §8b Guard 1 at the wrapper): each refused input
/// exits 3 with one stderr line naming the variable, and vpnc-script never runs.
#[test]
#[allow(clippy::too_many_lines, reason = "one flat table")]
fn refused_env_never_runs_vpnc_script() {
    type Row = (String, Vec<(String, String)>, &'static str);
    let mut rows: Vec<Row> = Vec::new();
    let o = |k: &str, v: &str| (k.to_owned(), v.to_owned());
    let shapes = [
        "10.0.0.0/8; rm -rf /",
        "$(id)",
        "`id`",
        "10.0.0.1/8",
        "0.0.0.0/0",
        "0.0.0.0/8",
        "127.0.0.0/8",
        "169.254.0.0/16",
        "169.0.0.0/8",
        "224.0.0.0/4",
        "224.0.0.0/8",
        "239.0.0.0/8",
        "10.0.0.0/\n8",
        "10.0.0.0/8\n",
        "10.0.0.0/33",
        "10.0.0.0/7",
        "10.0.0.0/08",
        "010.0.0.0/8",
        "256.0.0.0/8",
        "10.0.0/8",
        "10.0.0.0.0/8",
        "10.0.0.0",
        "10.0.0.0/8/8",
        "10.0.0.0/8,1",
        "\u{660}.0.0.0/8",
        "0000:0000:0000:0000:0000:0000:0000:0000/0",
        "0000:0000:0000:0000:0000:0000:0000:0001/128",
        "0000:0000:0000:0000:0000:ffff:0000:0000/96",
        "fe80:0000:0000:0000:0000:0000:0000:0000/16",
        "febf:0000:0000:0000:0000:0000:0000:0000/16",
        "ff02:0000:0000:0000:0000:0000:0000:0000/16",
        "2001:0db8:0000:0000:0000:0000:0000:0001/32",
        "2001:0db8:0000:0000:0000:0000:0000:0000/129",
        "2001:0db8:0000:0000:0000:0000:0000:0000/15",
        "2001:0DB8:0000:0000:0000:0000:0000:0000/32",
        "2001:db8::/32",
        "2001:0db8::0000:0000:0000:0000:0000/32",
        "",
    ];
    for s in shapes {
        rows.push((
            format!("include {s:?}"),
            vec![
                o("OCUI_ROUTING_MODE", "only"),
                o("OCUI_DNS_MODE", "server"),
                o("OCUI_INCLUDE_0", s),
            ],
            "OCUI_INCLUDE_0",
        ));
        rows.push((
            format!("extra {s:?}"),
            vec![
                o("OCUI_ROUTING_MODE", "server"),
                o("OCUI_DNS_MODE", "server"),
                o("OCUI_EXTRA_0", s),
            ],
            "OCUI_EXTRA_0",
        ));
    }
    for m in ["", "Only", "all", "server "] {
        rows.push((
            format!("mode {m:?}"),
            vec![o("OCUI_ROUTING_MODE", m), o("OCUI_DNS_MODE", "server")],
            "OCUI_ROUTING_MODE",
        ));
    }
    rows.push(("mode unset".into(), vec![], "OCUI_ROUTING_MODE"));
    let mut many = vec![o("OCUI_ROUTING_MODE", "only"), o("OCUI_DNS_MODE", "server")];
    many.extend((0..65).map(|i| o(&format!("OCUI_INCLUDE_{i}"), &format!("10.{i}.0.0/16"))));
    rows.push(("65 includes".into(), many, "OCUI_INCLUDE_64"));
    rows.push((
        "a gap".into(),
        vec![
            o("OCUI_ROUTING_MODE", "only"),
            o("OCUI_DNS_MODE", "server"),
            o("OCUI_INCLUDE_0", "10.0.0.0/8"),
            o("OCUI_INCLUDE_2", "10.2.0.0/16"),
        ],
        "OCUI_INCLUDE_2",
    ));
    rows.push((
        "empty after valid entries".into(),
        vec![
            o("OCUI_ROUTING_MODE", "server"),
            o("OCUI_DNS_MODE", "server"),
            o("OCUI_EXTRA_0", "10.0.0.0/8"),
            o("OCUI_EXTRA_1", "10.1.0.0/16"),
            o("OCUI_EXTRA_2", "10.2.0.0/16"),
            o("OCUI_EXTRA_3", ""),
        ],
        "OCUI_EXTRA_3",
    ));
    rows.push((
        "only without include".into(),
        vec![
            o("OCUI_ROUTING_MODE", "only"),
            o("OCUI_DNS_MODE", "server"),
            o("OCUI_EXTRA_0", "10.0.0.0/8"),
        ],
        "OCUI_INCLUDE_0",
    ));
    rows.push((
        "server with include".into(),
        vec![
            o("OCUI_ROUTING_MODE", "server"),
            o("OCUI_DNS_MODE", "server"),
            o("OCUI_INCLUDE_0", "10.0.0.0/8"),
        ],
        "OCUI_INCLUDE_0",
    ));
    rows.push((
        "duplicate across lists".into(),
        vec![
            o("OCUI_ROUTING_MODE", "only"),
            o("OCUI_DNS_MODE", "server"),
            o("OCUI_INCLUDE_0", "10.0.0.0/8"),
            o("OCUI_EXTRA_0", "10.0.0.0/8"),
        ],
        "OCUI_EXTRA_0",
    ));
    rows.push((
        "duplicate in one list".into(),
        vec![
            o("OCUI_ROUTING_MODE", "server"),
            o("OCUI_DNS_MODE", "server"),
            o("OCUI_EXTRA_0", V6),
            o("OCUI_EXTRA_1", V6),
        ],
        "OCUI_EXTRA_1",
    ));
    for bad in ["1;id", "01", "x", "", "99999"] {
        rows.push((
            format!("server count {bad:?}"),
            vec![
                o("OCUI_ROUTING_MODE", "server"),
                o("OCUI_DNS_MODE", "server"),
                o("CISCO_SPLIT_INC", bad),
            ],
            "CISCO_SPLIT_INC",
        ));
        rows.push((
            format!("server IPv6 count {bad:?}"),
            vec![
                o("OCUI_ROUTING_MODE", "server"),
                o("OCUI_DNS_MODE", "server"),
                o("CISCO_IPV6_SPLIT_INC", bad),
            ],
            "CISCO_IPV6_SPLIT_INC",
        ));
    }
    for (name, env, var) in rows {
        for shell in SHELLS {
            let d = Dir::new();
            let out = d.run(shell, &refs(&env), &[]);
            let err = String::from_utf8_lossy(&out.stderr);
            assert_eq!(out.status.code(), Some(3), "{shell:?} {name}: {err}");
            assert_eq!(
                err,
                format!("vpnc-wrapper: refused {var}\n"),
                "{shell:?} {name}"
            );
            assert!(d.seen().is_none(), "{shell:?} {name}: vpnc-script ran");
        }
    }
}

/// T24 (§13 unknown names ignored, §8b Guard 2; task 026 T22 adds `OCUI_DNS_FOO`, `OCUI_DNS_99`,
/// `OCUI_SEARCH_X`): `OCUI_SCRIPT`, an unknown `OCUI_*` and a
/// `PATH` holding look-alike tools change nothing; the fake sees the fixed `PATH`.
#[test]
fn unknown_names_and_path_are_ignored() {
    for shell in SHELLS {
        let d = Dir::new();
        let evil = d.path("evilbin");
        fs::create_dir(&evil).unwrap();
        let pwned = d.path("pwned");
        let trap = format!("#!/bin/sh\n: > '{}'\n", pwned.display());
        for tool in ["printenv", "route", "sh", "env", "expr"] {
            write_exec(&evil.join(tool), trap.as_bytes());
        }
        let evil_script = d.path("evil.sh");
        write_exec(&evil_script, trap.as_bytes());
        let evil_path = evil.to_str().unwrap().to_owned();
        let evil_script = evil_script.to_str().unwrap().to_owned();
        let mut cmd = Command::new("/bin/sh");
        match shell {
            Shell::ShC => {
                cmd.arg("-c").arg(d.wrapper.to_str().unwrap());
            }
            Shell::Dash => {
                cmd = Command::new("/bin/dash");
                cmd.arg(&d.wrapper);
            }
        }
        let out = cmd
            .env_clear()
            .env("PATH", &evil_path)
            .env("OCUI_SCRIPT", &evil_script)
            .env("OCUI_FOO", "1")
            .env("OCUI_ROUTING_MODE", "only")
            .env("OCUI_DNS_MODE", "custom")
            .env("OCUI_DNS_0", "9.9.9.9")
            .env("OCUI_DNS_FOO", "127.0.0.1")
            .env("OCUI_DNS_99", "127.0.0.1")
            .env("OCUI_SEARCH_X", "$(id)")
            .env("OCUI_INCLUDE_0", "10.0.0.0/8")
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{shell:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        let seen = d.seen().unwrap();
        assert_eq!(seen.env["PATH"], FIXED_PATH, "{shell:?}");
        assert_eq!(
            seen.env["OCUI_SCRIPT"], evil_script,
            "{shell:?}: passed through, unread"
        );
        assert_eq!(seen.env["CISCO_SPLIT_INC"], "1", "{shell:?}");
        // Task 026 (T22): unknown DNS-like names pass through unread and unchanged.
        assert_eq!(seen.env["OCUI_DNS_FOO"], "127.0.0.1", "{shell:?}");
        assert_eq!(seen.env["OCUI_DNS_99"], "127.0.0.1", "{shell:?}");
        assert_eq!(seen.env["OCUI_SEARCH_X"], "$(id)", "{shell:?}");
        assert_eq!(seen.env["INTERNAL_IP4_DNS"], "9.9.9.9", "{shell:?}");
        assert!(!seen.env.contains_key("OCUI_DNS_0"), "{shell:?}");
        assert!(!pwned.exists(), "{shell:?}: a planted tool ran");
    }
}

/// T25 (D7, §8b Guard 2): the `$0` rule.
#[test]
fn dollar_zero_rule() {
    let env = [("OCUI_ROUTING_MODE", "server"), ("OCUI_DNS_MODE", "server")];
    for shell in SHELLS {
        // A relative path.
        let d = Dir::new();
        let out = d.run_as(shell, "./x.vpnc-wrapper", &env, &[]);
        assert_eq!(out.status.code(), Some(3), "{shell:?} relative");
        assert_eq!(
            String::from_utf8_lossy(&out.stderr),
            "vpnc-wrapper: refused $0\n"
        );
        assert!(d.seen().is_none());
        // Another suffix (its sibling `x.vpnc-script2` would be the script).
        let d = Dir::named("x.vpnc-wrapper2", "x.vpnc-script2");
        let out = d.run(shell, &env, &[]);
        assert_eq!(out.status.code(), Some(3), "{shell:?} suffix");
        assert!(d.seen().is_none());
        // A character outside the set (a space in the directory).
        let d = Dir::named("a b/x.vpnc-wrapper", "a b/x.vpnc-script");
        let raw = d.wrapper.to_str().unwrap().to_owned();
        let path = match shell {
            Shell::ShC => raw.replace(' ', "\\ "),
            Shell::Dash => raw,
        };
        let out = d.run_as(shell, &path, &env, &[]);
        assert_eq!(out.status.code(), Some(3), "{shell:?} space");
        assert!(!d.path("a b/env").exists());
        // The pass side: absolute, in the set, `vpnc-wrapper` suffix.
        let d = Dir::new();
        let out = d.run(shell, &env, &[]);
        assert!(out.status.success(), "{shell:?}");
        assert!(d.seen().is_some());
    }
}

/// The DNS variables vpnc-script reads (task 026).
const DNS_VARS: [&str; 3] = ["INTERNAL_IP4_DNS", "INTERNAL_IP6_DNS", "CISCO_DEF_DOMAIN"];

const Q6: &str = "2620:00fe:0000:0000:0000:0000:0000:00fe";
const Q6B: &str = "2620:00fe:0000:0000:0000:0000:0000:0009";

/// The three DNS variables the fake saw (absent ones left out).
fn dns_seen(seen: &Seen) -> BTreeMap<String, String> {
    seen.env
        .iter()
        .filter(|(k, _)| DNS_VARS.contains(&k.as_str()))
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect()
}

/// A valid name of exactly `n` bytes (63-byte labels, then a shorter last one).
fn name_of(n: usize) -> String {
    let mut parts = Vec::new();
    let mut left = n;
    while left > 64 {
        parts.push("a".repeat(63));
        left -= 64;
    }
    parts.push("b".repeat(left));
    parts.join(".")
}

/// The gateway's own DNS values, which `custom` replaces.
const GATEWAY_DNS: [(&str, &str); 4] = [
    ("INTERNAL_IP4_DNS", "10.0.0.53 10.0.0.54"),
    ("INTERNAL_IP6_DNS", "fd00::53"),
    ("CISCO_DEF_DOMAIN", "gateway.example"),
    ("CISCO_SPLIT_DNS", "split.example"),
];

/// One T19 row: name, `OCUI_DNS_*` / `OCUI_SEARCH_*` input, the DNS variables expected.
type Case<'a> = (&'a str, Vec<(&'a str, &'a str)>, Vec<(&'a str, &'a str)>);

/// T19 (task 026, AC3, §13 custom → exact env, §8 4 + 8, D1 c, D12, OS states): `custom` sets
/// exactly `INTERNAL_IP4_DNS` (every server, Profile order), `INTERNAL_IP6_DNS` (the IPv6 ones)
/// and `CISCO_DEF_DOMAIN`, replacing the gateway's; every other variable reaches vpnc-script as
/// it was; the same for every `reason`, so disconnect restores from what connect applied.
#[test]
#[allow(clippy::too_many_lines, reason = "one flat table")]
fn custom_dns_sets_exactly_three_variables() {
    let n253 = name_of(253);
    let l63 = format!("{}.example", "c".repeat(63));
    let cases: Vec<Case<'_>> = vec![
        (
            "v4 + v6 in Profile order, two domains",
            vec![
                ("OCUI_DNS_0", "9.9.9.9"),
                ("OCUI_DNS_1", Q6),
                ("OCUI_DNS_2", "1.1.1.1"),
                ("OCUI_SEARCH_0", "corp.example"),
                ("OCUI_SEARCH_1", "eng.corp.example"),
            ],
            vec![
                (
                    "INTERNAL_IP4_DNS",
                    "9.9.9.9 2620:00fe:0000:0000:0000:0000:0000:00fe 1.1.1.1",
                ),
                ("INTERNAL_IP6_DNS", Q6),
                ("CISCO_DEF_DOMAIN", "corp.example eng.corp.example"),
            ],
        ),
        (
            "v6 first",
            vec![("OCUI_DNS_0", Q6), ("OCUI_DNS_1", "9.9.9.9")],
            vec![
                (
                    "INTERNAL_IP4_DNS",
                    "2620:00fe:0000:0000:0000:0000:0000:00fe 9.9.9.9",
                ),
                ("INTERNAL_IP6_DNS", Q6),
            ],
        ),
        (
            "only v4: the gateway's IPv6 DNS and domain are dropped",
            vec![("OCUI_DNS_0", "9.9.9.9"), ("OCUI_DNS_1", "1.1.1.1")],
            vec![("INTERNAL_IP4_DNS", "9.9.9.9 1.1.1.1")],
        ),
        (
            "only v6, two servers",
            vec![("OCUI_DNS_0", Q6), ("OCUI_DNS_1", Q6B)],
            vec![
                (
                    "INTERNAL_IP4_DNS",
                    "2620:00fe:0000:0000:0000:0000:0000:00fe 2620:00fe:0000:0000:0000:0000:0000:0009",
                ),
                (
                    "INTERNAL_IP6_DNS",
                    "2620:00fe:0000:0000:0000:0000:0000:00fe 2620:00fe:0000:0000:0000:0000:0000:0009",
                ),
            ],
        ),
        (
            "only v6 + a domain",
            vec![("OCUI_DNS_0", Q6), ("OCUI_SEARCH_0", "corp.example")],
            vec![
                ("INTERNAL_IP4_DNS", Q6),
                ("INTERNAL_IP6_DNS", Q6),
                ("CISCO_DEF_DOMAIN", "corp.example"),
            ],
        ),
    ];
    for (name, ocui, want) in cases {
        for reason in [
            "pre-init",
            "connect",
            "disconnect",
            "reconnect",
            "attempt-reconnect",
        ] {
            let mut env: Vec<(&str, &str)> = vec![
                ("OCUI_ROUTING_MODE", "server"),
                ("OCUI_DNS_MODE", "custom"),
                ("reason", reason),
                ("INTERNAL_IP4_ADDRESS", "10.9.9.9"),
                ("TUNDEV", "utun9"),
            ];
            env.extend(GATEWAY_DNS);
            env.extend(ocui.iter().copied());
            for (shell, seen) in ran(&env, &[]) {
                assert_eq!(dns_seen(&seen), map(&want), "{shell:?} {name} {reason}");
                // Every other variable is as it was, minus the OCUI_* the wrapper read.
                let mut rest = seen.env.clone();
                rest.retain(|k, _| !DNS_VARS.contains(&k.as_str()));
                let mut was: BTreeMap<String, String> = env
                    .iter()
                    .filter(|(k, _)| !k.starts_with("OCUI_") && !DNS_VARS.contains(k))
                    .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
                    .collect();
                was.insert("PATH".into(), FIXED_PATH.into());
                rest.retain(|k, _| k != "PWD" && k != "SHLVL" && k != "_" && k != "OLDPWD");
                assert_eq!(rest, was, "{shell:?} {name} {reason}");
            }
        }
    }
    // §8: 4 servers and 8 domains (one with a 63-byte label, one of 253 bytes) pass.
    let mut env: Vec<(String, String)> = vec![
        ("OCUI_ROUTING_MODE".into(), "server".into()),
        ("OCUI_DNS_MODE".into(), "custom".into()),
    ];
    for (i, s) in ["9.9.9.9", "1.1.1.1", Q6, "8.8.8.8"].iter().enumerate() {
        env.push((format!("OCUI_DNS_{i}"), (*s).to_owned()));
    }
    let mut domains: Vec<String> = (0..6).map(|i| format!("d{i}.example")).collect();
    domains.push(l63.clone());
    domains.push(n253.clone());
    for (i, d) in domains.iter().enumerate() {
        env.push((format!("OCUI_SEARCH_{i}"), d.clone()));
    }
    for (shell, seen) in ran(&refs(&env), &[]) {
        assert_eq!(
            seen.env["INTERNAL_IP4_DNS"],
            format!("9.9.9.9 1.1.1.1 {Q6} 8.8.8.8"),
            "{shell:?}"
        );
        assert_eq!(seen.env["CISCO_DEF_DOMAIN"], domains.join(" "), "{shell:?}");
        assert!(seen.with("OCUI_").is_empty(), "{shell:?}");
    }
}

/// T20 (task 026, AC3 server → untouched): `server` leaves openconnect's DNS variables
/// byte-equal, and absent when it set none.
#[test]
fn server_dns_leaves_openconnect_values() {
    let mut env = vec![("OCUI_ROUTING_MODE", "server"), ("OCUI_DNS_MODE", "server")];
    env.extend(GATEWAY_DNS);
    for (shell, seen) in ran(&env, &[]) {
        let mut want = map(&GATEWAY_DNS[..3]);
        assert_eq!(dns_seen(&seen), want, "{shell:?}");
        assert_eq!(seen.env["CISCO_SPLIT_DNS"], "split.example", "{shell:?}");
        want.clear();
    }
    for (shell, seen) in ran(
        &[("OCUI_ROUTING_MODE", "server"), ("OCUI_DNS_MODE", "server")],
        &[],
    ) {
        assert!(dns_seen(&seen).is_empty(), "{shell:?}");
        assert!(!seen.env.contains_key("CISCO_SPLIT_DNS"), "{shell:?}");
    }
}

/// T21 (task 026, AC3 invalid → non-zero, §13, §8b G1b): each refused DNS input exits 3 with one
/// stderr line naming the variable, and vpnc-script never runs.
#[test]
#[allow(clippy::too_many_lines, reason = "one flat table")]
fn refused_dns_env_never_runs_vpnc_script() {
    type Row = (String, Vec<(String, String)>, String);
    let mut rows: Vec<Row> = Vec::new();
    let o = |k: &str, v: &str| (k.to_owned(), v.to_owned());
    let base = |mode: &str| vec![o("OCUI_ROUTING_MODE", "server"), o("OCUI_DNS_MODE", mode)];
    let label64 = format!("{}.example", "a".repeat(64));
    let name254 = name_of(254);
    // §8b shapes and wrapper-specific shapes, each as a server and as a domain.
    let shapes: Vec<String> = [
        "1.1.1.1; id",
        "$(id)",
        "`id`",
        "8.8.8.8\n",
        "127.0.0.1",
        "0.0.0.0",
        "224.0.0.1",
        "fe80::1",
        "-x.com",
        "x..com",
        "a.com.",
        "exa mple.com",
        "*.com",
        "2001:db8::1",
        "2001:0DB8:0000:0000:0000:0000:0000:0001",
        "240.0.0.1",
        "255.255.255.255",
        "0000:0000:0000:0000:0000:0000:0000:0001",
        "0000:0000:0000:0000:0000:ffff:0909:0909",
        "fe80:0000:0000:0000:0000:0000:0000:0001",
        "febf:0000:0000:0000:0000:0000:0000:0001",
        "ff02:0000:0000:0000:0000:0000:0000:0001",
        "09.9.9.9",
        "9.9.9.9/32",
        "Corp.example",
        "b\u{fc}cher.example",
        "9.9.9.9,1",
        "\u{669}.9.9.9",
        "corp.example/",
        "a_b.example",
        "a.b.c.1",
        "",
    ]
    .iter()
    .map(|s| (*s).to_owned())
    .chain([label64.clone(), name254.clone()])
    .collect();
    for s in &shapes {
        let mut env = base("custom");
        env.push(o("OCUI_DNS_0", s));
        rows.push((format!("server {s:?}"), env, "OCUI_DNS_0".into()));
        let mut env = base("custom");
        env.push(o("OCUI_DNS_0", "9.9.9.9"));
        env.push(o("OCUI_SEARCH_0", s));
        rows.push((format!("domain {s:?}"), env, "OCUI_SEARCH_0".into()));
    }
    for m in ["", "Custom", "manual", "server ", "custom\n"] {
        let mut env = vec![o("OCUI_ROUTING_MODE", "server"), o("OCUI_DNS_MODE", m)];
        env.push(o("OCUI_DNS_0", "9.9.9.9"));
        rows.push((format!("mode {m:?}"), env, "OCUI_DNS_MODE".into()));
    }
    rows.push((
        "mode unset".into(),
        vec![o("OCUI_ROUTING_MODE", "server")],
        "OCUI_DNS_MODE".into(),
    ));
    let mut five = base("custom");
    for (i, s) in ["9.9.9.9", "1.1.1.1", "8.8.8.8", "8.8.4.4", "9.9.9.10"]
        .iter()
        .enumerate()
    {
        five.push(o(&format!("OCUI_DNS_{i}"), s));
    }
    rows.push(("5 servers".into(), five, "OCUI_DNS_4".into()));
    let mut nine = base("custom");
    nine.push(o("OCUI_DNS_0", "9.9.9.9"));
    for i in 0..9 {
        nine.push(o(&format!("OCUI_SEARCH_{i}"), &format!("d{i}.example")));
    }
    rows.push(("9 domains".into(), nine, "OCUI_SEARCH_8".into()));
    let mut gap = base("custom");
    gap.push(o("OCUI_DNS_0", "9.9.9.9"));
    gap.push(o("OCUI_DNS_2", "1.1.1.1"));
    rows.push(("server gap".into(), gap, "OCUI_DNS_2".into()));
    let mut gap = base("custom");
    gap.push(o("OCUI_DNS_0", "9.9.9.9"));
    gap.push(o("OCUI_SEARCH_1", "corp.example"));
    rows.push(("domain gap".into(), gap, "OCUI_SEARCH_1".into()));
    rows.push((
        "custom without a server".into(),
        base("custom"),
        "OCUI_DNS_0".into(),
    ));
    let mut only_domain = base("custom");
    only_domain.push(o("OCUI_SEARCH_0", "corp.example"));
    rows.push((
        "custom with only a domain".into(),
        only_domain,
        "OCUI_DNS_0".into(),
    ));
    let mut srv = base("server");
    srv.push(o("OCUI_DNS_0", "9.9.9.9"));
    rows.push(("server with a server".into(), srv, "OCUI_DNS_0".into()));
    let mut srv = base("server");
    srv.push(o("OCUI_SEARCH_0", "corp.example"));
    rows.push(("server with a domain".into(), srv, "OCUI_SEARCH_0".into()));
    let mut dup = base("custom");
    dup.push(o("OCUI_DNS_0", Q6));
    dup.push(o("OCUI_DNS_1", Q6));
    rows.push(("duplicate servers".into(), dup, "OCUI_DNS_1".into()));
    let mut dup = base("custom");
    dup.push(o("OCUI_DNS_0", "9.9.9.9"));
    dup.push(o("OCUI_SEARCH_0", "corp.example"));
    dup.push(o("OCUI_SEARCH_1", "corp.example"));
    rows.push(("duplicate domains".into(), dup, "OCUI_SEARCH_1".into()));
    for (name, env, var) in rows {
        for shell in SHELLS {
            let d = Dir::new();
            let out = d.run(shell, &refs(&env), &[]);
            let err = String::from_utf8_lossy(&out.stderr);
            assert_eq!(out.status.code(), Some(3), "{shell:?} {name}: {err}");
            assert_eq!(
                err,
                format!("vpnc-wrapper: refused {var}\n"),
                "{shell:?} {name}"
            );
            assert!(d.seen().is_none(), "{shell:?} {name}: vpnc-script ran");
        }
    }
}
