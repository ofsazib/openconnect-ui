//! Task 029 AS-*: the `osascript` argv builder (guard G1).

use std::path::{Path, PathBuf};

use proptest::prelude::*;

use super::applescript::ADMIN_SUFFIX;
use super::*;

const BUNDLE: &str = "/Applications/OpenConnect UI.app";

fn script_path(bundle: &str, kind: ScriptKind) -> PathBuf {
    PathBuf::from(format!(
        "{bundle}/Contents/Resources/helper/{}",
        kind.file_name()
    ))
}

fn checked(bundle: &str, kind: ScriptKind) -> CheckedScript {
    CheckedScript::new(kind, Path::new(bundle), &script_path(bundle, kind)).unwrap()
}

fn uid(n: u32) -> AllowedUid {
    AllowedUid::new(n).unwrap()
}

/// The test's own `AppleScript` reader: the string literal after `do shell script `, unescaped
/// (`\\` → `\`, `\"` → `"`), and the text after it.
fn decode_literal(text: &str) -> (String, String) {
    let rest = text.strip_prefix("do shell script \"").expect("prefix");
    let mut out = String::new();
    let mut chars = rest.char_indices();
    while let Some((i, c)) = chars.next() {
        match c {
            '\\' => {
                let (_, next) = chars.next().expect("escape");
                assert!(next == '\\' || next == '"', "only \\\\ and \\\" escapes");
                out.push(next);
            }
            '"' => return (out, rest[i + 1..].to_owned()),
            c => out.push(c),
        }
    }
    panic!("unterminated literal");
}

/// The test's own `/bin/sh` word splitter for the forms the builder may write: single-quoted
/// runs, a backslash-escaped character outside quotes, and spaces between words.
fn sh_words(s: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut cur: Option<String> = None;
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        match c {
            ' ' => {
                if let Some(w) = cur.take() {
                    words.push(w);
                }
            }
            '\'' => {
                let w = cur.get_or_insert_with(String::new);
                loop {
                    match chars.next().expect("unterminated quote") {
                        '\'' => break,
                        c => w.push(c),
                    }
                }
            }
            '\\' => cur
                .get_or_insert_with(String::new)
                .push(chars.next().expect("escape")),
            c => {
                assert!(
                    c.is_ascii_alphanumeric() || "/_.-".contains(c),
                    "unquoted shell metacharacter {c:?}"
                );
                cur.get_or_insert_with(String::new).push(c);
            }
        }
    }
    words.extend(cur);
    words
}

fn roundtrip(bundle: &str, n: u32) -> Vec<String> {
    let argv = admin_argv(
        &checked(bundle, ScriptKind::Install),
        ScriptArgs::Install(uid(n)),
    )
    .unwrap();
    let [prog, e, text] = argv.as_slice();
    assert_eq!(prog, "/usr/bin/osascript");
    assert_eq!(e, "-e");
    let (sh, tail) = decode_literal(text);
    assert_eq!(
        tail,
        format!(" with prompt \"{INSTALL_PROMPT}\"{ADMIN_SUFFIX}")
    );
    sh_words(&sh)
}

#[test]
fn install_argv_is_exactly_the_fixed_text() {
    let argv = admin_argv(
        &checked(BUNDLE, ScriptKind::Install),
        ScriptArgs::Install(uid(501)),
    )
    .unwrap();
    assert_eq!(
        argv.as_slice(),
        &[
            "/usr/bin/osascript".to_owned(),
            "-e".to_owned(),
            "do shell script \"/bin/bash '/Applications/OpenConnect UI.app/Contents/Resources/helper/install.sh' '501'\" with prompt \"OpenConnect UI needs to install its Helper. Updating stops a VPN connection that is up.\" with administrator privileges".to_owned(),
        ]
    );
}

#[test]
fn uninstall_argv_has_no_uid() {
    let argv = admin_argv(
        &checked(BUNDLE, ScriptKind::Uninstall),
        ScriptArgs::Uninstall,
    )
    .unwrap();
    assert_eq!(
        argv.as_slice()[2],
        "do shell script \"/bin/bash '/Applications/OpenConnect UI.app/Contents/Resources/helper/uninstall.sh'\" with prompt \"OpenConnect UI needs to remove its Helper. A VPN connection that is up stops.\" with administrator privileges"
    );
}

#[test]
fn prompt_text_says_the_tunnel_stops() {
    let argv = admin_argv(
        &checked(BUNDLE, ScriptKind::Install),
        ScriptArgs::Install(uid(501)),
    )
    .unwrap();
    assert!(argv.as_slice()[2].contains(
        "with prompt \"OpenConnect UI needs to install its Helper. Updating stops a VPN connection that is up.\""
    ));
}

#[test]
fn special_characters_round_trip_quoted() {
    for name in [
        "A B",
        "it's",
        "say \"hi\"",
        "back\\slash",
        "back\\\"both",
        "$(id)",
        "`id`",
        "a; rm -rf ~ ;b",
        "x\" & (do shell script \"id\") & \"",
        "a'; rm -rf ~ ;'b",
        "café é",
        "trail\\",
    ] {
        let bundle = format!("/tmp/{name}.app");
        let words = roundtrip(&bundle, 501);
        assert_eq!(
            words,
            vec![
                "/bin/bash".to_owned(),
                script_path(&bundle, ScriptKind::Install)
                    .to_str()
                    .unwrap()
                    .to_owned(),
                "501".to_owned()
            ],
            "{name:?}"
        );
    }
}

proptest! {
    #[test]
    fn printable_names_round_trip(name in "[ -~]{1,40}", n in 1u32..=u32::MAX - 1) {
        prop_assume!(!name.contains('/') && name != "." && name != "..");
        let bundle = format!("/tmp/{name}.app");
        let words = roundtrip(&bundle, n);
        prop_assert_eq!(words, vec![
            "/bin/bash".to_owned(),
            script_path(&bundle, ScriptKind::Install).to_str().unwrap().to_owned(),
            n.to_string(),
        ]);
    }
}

#[test]
fn paths_outside_the_bundle_are_refused() {
    let k = ScriptKind::Install;
    let b = Path::new(BUNDLE);
    let cases: Vec<(&str, PathBuf)> = vec![
        ("other dir", PathBuf::from("/tmp/x/install.sh")),
        ("sibling app", script_path("/Applications/Other.app", k)),
        (
            "dot-dot",
            PathBuf::from(format!(
                "{BUNDLE}/Contents/Resources/helper/../../../../x/install.sh"
            )),
        ),
        (
            "dot",
            PathBuf::from(format!("{BUNDLE}/Contents/Resources/helper/./install.sh")),
        ),
        ("wrong kind", script_path(BUNDLE, ScriptKind::Uninstall)),
        (
            "relative",
            PathBuf::from("OpenConnect UI.app/Contents/Resources/helper/install.sh"),
        ),
        (
            "extra component",
            PathBuf::from(format!(
                "{BUNDLE}/Contents/Resources/helper/install.sh/extra"
            )),
        ),
        (
            "double slash",
            PathBuf::from(format!("{BUNDLE}/Contents/Resources//helper/install.sh")),
        ),
        (
            "trailing slash",
            PathBuf::from(format!("{BUNDLE}/Contents/Resources/helper/install.sh/")),
        ),
    ];
    for (what, p) in cases {
        assert_eq!(
            CheckedScript::new(k, b, &p),
            Err(Refusal::OutsideBundle),
            "{what}"
        );
    }
}

#[test]
fn a_bundle_that_is_not_plain_absolute_is_refused() {
    for bundle in [
        "relative.app",
        "/",
        "/a/../b.app",
        "/a/./b.app",
        "/a//b.app",
        "/a/b.app/",
    ] {
        let p = PathBuf::from(format!("{bundle}/Contents/Resources/helper/install.sh"));
        assert_eq!(
            CheckedScript::new(ScriptKind::Install, Path::new(bundle), &p),
            Err(Refusal::OutsideBundle),
            "{bundle}"
        );
    }
}

#[test]
fn default_branch_refuses_a_shape_no_detector_lists() {
    // A look-alike defined here: the right directory, a file name with a suffix.
    let p = PathBuf::from(format!(
        "{BUNDLE}/Contents/Resources/helper/install.sh.evil"
    ));
    assert_eq!(
        CheckedScript::new(ScriptKind::Install, Path::new(BUNDLE), &p),
        Err(Refusal::OutsideBundle)
    );
}

#[test]
fn control_bytes_length_and_utf8() {
    for c in ['\n', '\r', '\t', '\0', '\x7f', '\x1b'] {
        let bundle = format!("/tmp/a{c}b.app");
        assert_eq!(
            CheckedScript::new(
                ScriptKind::Install,
                Path::new(&bundle),
                &script_path(&bundle, ScriptKind::Install)
            ),
            Err(Refusal::ControlChar),
            "{c:?}"
        );
    }
    let suffix_len = "/Contents/Resources/helper/install.sh".len();
    let at = |total: usize| format!("/{}.app", "a".repeat(total - suffix_len - 5));
    let ok = at(MAX_SCRIPT_PATH);
    let p = script_path(&ok, ScriptKind::Install);
    assert_eq!(p.as_os_str().len(), MAX_SCRIPT_PATH);
    assert!(CheckedScript::new(ScriptKind::Install, Path::new(&ok), &p).is_ok());
    let long = at(MAX_SCRIPT_PATH + 1);
    let p = script_path(&long, ScriptKind::Install);
    assert_eq!(p.as_os_str().len(), MAX_SCRIPT_PATH + 1);
    assert_eq!(
        CheckedScript::new(ScriptKind::Install, Path::new(&long), &p),
        Err(Refusal::TooLong)
    );
    #[cfg(unix)]
    {
        use std::ffi::OsStr;
        use std::os::unix::ffi::OsStrExt;
        let bundle = Path::new(OsStr::from_bytes(b"/tmp/\xff.app"));
        let mut p = bundle.as_os_str().to_owned();
        p.push("/Contents/Resources/helper/install.sh");
        assert_eq!(
            CheckedScript::new(ScriptKind::Install, bundle, Path::new(&p)),
            Err(Refusal::NotUtf8)
        );
    }
}

#[test]
fn uid_bounds() {
    assert_eq!(AllowedUid::new(0), None);
    assert_eq!(AllowedUid::new(u32::MAX), None);
    for n in [1, 501, 4_294_967_294] {
        let u = AllowedUid::new(n).unwrap();
        assert_eq!(u.get(), n);
        let s = u.to_string();
        assert!(s.bytes().all(|b| b.is_ascii_digit()), "{s}");
        assert_eq!(s, n.to_string());
    }
}

#[test]
fn kind_and_args_must_match() {
    assert_eq!(
        admin_argv(
            &checked(BUNDLE, ScriptKind::Uninstall),
            ScriptArgs::Install(uid(501))
        ),
        Err(Refusal::OutsideBundle)
    );
    assert_eq!(
        admin_argv(&checked(BUNDLE, ScriptKind::Install), ScriptArgs::Uninstall),
        Err(Refusal::OutsideBundle)
    );
}
