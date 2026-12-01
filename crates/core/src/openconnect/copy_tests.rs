//! Tests of the copy manifest format and the copy rules (task 031: T1–T5).

use proptest::prelude::*;

use super::*;

const H0: &str = "0000000000000000000000000000000000000000000000000000000000000000";
const HA: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const HF: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

/// A well-formed manifest with `libs` (names, sorted by the caller) in `lib/`.
fn text(libs: &[&str]) -> String {
    let mut lines = vec![format!("{HF}  bin/openconnect")];
    lines.push(format!("{H0}  etc/gnutls-config"));
    lines.push(format!("{H0}  etc/vpnc-script"));
    lines.push(format!("{HA}  etc/vpnc-wrapper"));
    for l in libs {
        lines.push(format!("{H0}  lib/{l}"));
    }
    let mut s = lines.join("\n");
    s.push('\n');
    s
}

/// T1: a well-formed manifest parses, its entries are the listed paths with their hashes, and
/// render gives the same bytes back.
#[test]
fn well_formed_manifest_parses_and_renders_back() {
    let t = text(&["libgnutls.30.dylib", "libz+x_1-2.dylib"]);
    let m = Manifest::parse(t.as_bytes()).unwrap();
    let rels: Vec<String> = m.entries().iter().map(|e| e.path.rel()).collect();
    assert_eq!(
        rels,
        [
            "bin/openconnect",
            "etc/gnutls-config",
            "etc/vpnc-script",
            "etc/vpnc-wrapper",
            "lib/libgnutls.30.dylib",
            "lib/libz+x_1-2.dylib"
        ]
    );
    assert_eq!(m.entries()[0].sha256[0], 0x01);
    assert_eq!(m.entries()[0].sha256[31], 0xef);
    assert_eq!(m.entries()[3].sha256, [0xaa; 32]);
    assert_eq!(m.render(), t);
    assert_eq!(
        m.names_in("lib"),
        ["libgnutls.30.dylib", "libz+x_1-2.dylib"]
    );
    assert_eq!(
        m.names_in("etc"),
        ["gnutls-config", "vpnc-script", "vpnc-wrapper"]
    );
    assert_eq!(m.names_in("bin"), ["openconnect"]);
    // No lib/ entry at all is a valid copy too.
    assert!(Manifest::parse(text(&[]).as_bytes()).is_ok());
}

/// T3 (§8, §13 parser): each malformed shape is refused with its own error.
#[test]
#[allow(clippy::too_many_lines, reason = "one row per refused shape")]
fn manifest_refusals() {
    use ManifestError as E;
    let ok = text(&["liba.dylib"]);
    let swap = |from: &str, to: &str| ok.replacen(from, to, 1);
    let rows: Vec<(&str, String, ManifestError)> = vec![
        ("blank line", ok.replacen('\n', "\n\n", 1), E::BlankLine),
        ("trailing blank line", format!("{ok}\n"), E::BlankLine),
        (
            "duplicate path",
            format!("{ok}{H0}  lib/liba.dylib\n"),
            E::Duplicate,
        ),
        (
            "dotdot",
            swap("lib/liba.dylib", "lib/../bin/x.dylib"),
            E::BadPath,
        ),
        (
            "dotdot lib name",
            swap("lib/liba.dylib", "lib/..dylib"),
            E::BadPath,
        ),
        (
            "absolute",
            swap("bin/openconnect", "/bin/openconnect"),
            E::BadPath,
        ),
        ("hash 63", swap(HF, &HF[1..]), E::BadHash),
        ("hash 65", swap(HF, &format!("{HF}0")), E::BadHash),
        ("uppercase hash", swap(HF, &HF.to_uppercase()), E::BadHash),
        ("non-hex g", swap(HF, &format!("g{}", &HF[1..])), E::BadHash),
        (
            "one space",
            swap(&format!("{HF}  bin"), &format!("{HF} bin")),
            E::BadSeparator,
        ),
        (
            "tab",
            swap(&format!("{HF}  bin"), &format!("{HF}\tbin")),
            E::BadSeparator,
        ),
        (
            "three spaces",
            swap(&format!("{HF}  bin"), &format!("{HF}   bin")),
            E::BadPath,
        ),
        ("CR", ok.replace('\n', "\r\n"), E::CarriageReturn),
        (
            "no final newline",
            ok.trim_end().to_owned(),
            E::NoFinalNewline,
        ),
        ("empty", String::new(), E::MissingRequired),
        (
            "unsorted",
            text(&[]).replacen(
                &format!("{H0}  etc/vpnc-script\n{HA}  etc/vpnc-wrapper\n"),
                &format!("{HA}  etc/vpnc-wrapper\n{H0}  etc/vpnc-script\n"),
                1,
            ),
            E::Unsorted,
        ),
        (
            "missing bin/openconnect",
            ok.replacen(&format!("{HF}  bin/openconnect\n"), "", 1),
            E::MissingRequired,
        ),
        (
            "missing etc/vpnc-script",
            ok.replacen(&format!("{H0}  etc/vpnc-script\n"), "", 1),
            E::MissingRequired,
        ),
        (
            "missing etc/vpnc-wrapper",
            ok.replacen(&format!("{HA}  etc/vpnc-wrapper\n"), "", 1),
            E::MissingRequired,
        ),
        ("share/x", format!("{ok}{H0}  share/x\n"), E::BadPath),
        (
            "lib/sub/x.dylib",
            swap("lib/liba.dylib", "lib/sub/x.dylib"),
            E::BadPath,
        ),
        ("lib/x.so", swap("lib/liba.dylib", "lib/x.so"), E::BadPath),
        (
            "lib/.x.dylib",
            swap("lib/liba.dylib", "lib/.x.dylib"),
            E::BadPath,
        ),
        (
            "lib/ empty name",
            swap("lib/liba.dylib", "lib/"),
            E::BadPath,
        ),
        (
            "bin/other",
            swap("bin/openconnect", "bin/openconnectx"),
            E::BadPath,
        ),
        (
            "name 129",
            swap("lib/liba.dylib", &format!("lib/{}.dylib", "a".repeat(123))),
            E::BadPath,
        ),
        // A path no detector knows: defined here (rule 5 of _Guards_).
        (
            "test-defined tools/evil",
            format!("{ok}{H0}  tools/evil\n"),
            E::BadPath,
        ),
    ];
    for (name, t, want) in rows {
        assert_eq!(Manifest::parse(t.as_bytes()), Err(want), "{name}");
    }
    assert_eq!(
        Manifest::parse(&[0xff, b'\n']),
        Err(ManifestError::NotUtf8),
        "non-UTF-8"
    );
}

/// T4: the caps, both sides.
#[test]
fn manifest_boundaries() {
    // 257 lines pass (253 libs + 4 required paths), 258 are refused (task 031.02).
    assert_eq!(MAX_MANIFEST_LINES, 257);
    assert_eq!(MAX_LIBS, 253);
    let names: Vec<String> = (0..MAX_LIBS).map(|i| format!("l{i:04}.dylib")).collect();
    let refs: Vec<&str> = names.iter().map(String::as_str).collect();
    let max = text(&refs);
    assert_eq!(max.lines().count(), 257);
    assert!(Manifest::parse(max.as_bytes()).is_ok());
    let over = format!("{max}{H0}  lib/zzzz.dylib\n");
    assert_eq!(
        Manifest::parse(over.as_bytes()),
        Err(ManifestError::TooManyLines)
    );
    // Lib name 128 bytes pass, 129 are refused.
    let n128 = format!("{}.dylib", "a".repeat(MAX_LIB_NAME - 6));
    assert_eq!(n128.len(), 128);
    assert!(LibName::parse(&n128).is_ok());
    assert!(Manifest::parse(text(&[&n128]).as_bytes()).is_ok());
    let n129 = format!("a{n128}");
    assert_eq!(LibName::parse(&n129), Err(ManifestError::BadPath));
    // Exactly 64 KiB is not TooLarge (it fails a later rule); one byte more is.
    let at = vec![b'x'; MAX_MANIFEST];
    assert_ne!(Manifest::parse(&at), Err(ManifestError::TooLarge));
    let more = vec![b'x'; MAX_MANIFEST + 1];
    assert_eq!(Manifest::parse(&more), Err(ManifestError::TooLarge));
    // Manifest::new: 258 entries refused.
    let mut entries = Manifest::parse(max.as_bytes()).unwrap().entries().to_vec();
    entries.push(ManifestEntry {
        path: CopyPath::parse("lib/zzzz.dylib").unwrap(),
        sha256: [0; 32],
    });
    assert_eq!(Manifest::new(entries), Err(ManifestError::TooManyLines));
}

/// `Manifest::new` sorts, and refuses a duplicate or a missing required path.
#[test]
fn manifest_new_sorts_and_checks() {
    let e = |p: &str| ManifestEntry {
        path: CopyPath::parse(p).unwrap(),
        sha256: [7; 32],
    };
    let m = Manifest::new(vec![
        e("lib/b.dylib"),
        e("etc/vpnc-wrapper"),
        e("lib/a.dylib"),
        e("bin/openconnect"),
        e("etc/vpnc-script"),
        e("etc/gnutls-config"),
    ])
    .unwrap();
    assert_eq!(Manifest::parse(m.render().as_bytes()), Ok(m.clone()));
    assert_eq!(m.names_in("lib"), ["a.dylib", "b.dylib"]);
    assert_eq!(
        Manifest::new(vec![e("bin/openconnect"), e("etc/vpnc-script")]),
        Err(ManifestError::MissingRequired)
    );
    // T6 (task 031.02, G3): the pre-031.02 three required paths are refused: the copy must list
    // `etc/gnutls-config`.
    assert_eq!(
        Manifest::new(vec![
            e("bin/openconnect"),
            e("etc/vpnc-script"),
            e("etc/vpnc-wrapper"),
        ]),
        Err(ManifestError::MissingRequired)
    );
    assert_eq!(
        Manifest::new(vec![
            e("bin/openconnect"),
            e("etc/gnutls-config"),
            e("etc/vpnc-script"),
            e("etc/vpnc-wrapper"),
            e("etc/vpnc-wrapper"),
        ]),
        Err(ManifestError::Duplicate)
    );
}

fn lib_name() -> impl Strategy<Value = String> {
    "[A-Za-z0-9][A-Za-z0-9._+-]{0,40}".prop_map(|s| format!("{s}.dylib"))
}

proptest! {
    /// T2: any valid entry set renders to a manifest that parses back to the same set, sorted.
    #[test]
    fn manifest_round_trip(
        libs in proptest::collection::btree_set(lib_name(), 0..20),
        hashes in proptest::collection::vec(proptest::array::uniform32(any::<u8>()), 23),
    ) {
        let mut entries: Vec<ManifestEntry> = CopyPath::REQUIRED
            .iter()
            .cloned()
            .chain(libs.iter().map(|n| CopyPath::Lib(LibName::parse(n).unwrap())))
            .zip(hashes.iter().cycle())
            .map(|(path, h)| ManifestEntry { path, sha256: *h })
            .collect();
        entries.reverse();
        let m = Manifest::new(entries).unwrap();
        let text = m.render();
        let back = Manifest::parse(text.as_bytes()).unwrap();
        prop_assert_eq!(&back, &m);
        prop_assert_eq!(back.render(), text);
        let rels: Vec<String> = back.entries().iter().map(|e| e.path.rel()).collect();
        let mut sorted = rels.clone();
        sorted.sort();
        prop_assert_eq!(rels, sorted);
    }
}

const ME: Expect = Expect { uid: 501, gid: 20 };

const fn meta(kind: FileKind, uid: u32, gid: u32, mode: u32) -> CopyMeta {
    CopyMeta {
        kind,
        uid,
        gid,
        mode,
        nlink: 1,
        size: 10,
        acl: false,
    }
}

/// T5 / T15 (unit level): the file rule, one row per shape.
#[test]
fn file_rule_rows() {
    use CopyReason as R;
    use FileKind as K;
    let bin = CopyPath::Openconnect;
    let lib = CopyPath::parse("lib/x.dylib").unwrap();
    let ok_bin = meta(K::Regular, 501, 20, 0o100_755);
    let ok_lib = meta(K::Regular, 501, 20, 0o100_644);
    assert_eq!(check_file_meta(&ok_bin, &bin, ME), Ok(()));
    assert_eq!(check_file_meta(&ok_lib, &lib, ME), Ok(()));
    for path in [CopyPath::VpncScript, CopyPath::VpncWrapper] {
        assert_eq!(check_file_meta(&ok_bin, &path, ME), Ok(()));
    }
    // Task 031.02: the priority file is data, exactly 0644; 0755 is refused.
    let conf = CopyPath::GnutlsConfig;
    assert_eq!(check_file_meta(&ok_lib, &conf, ME), Ok(()));
    assert_eq!(
        check_file_meta(&ok_bin, &conf, ME),
        Err(CopyReason::FileMode)
    );
    let with = |f: fn(&mut CopyMeta)| {
        let mut m = ok_bin;
        f(&mut m);
        m
    };
    let rows: Vec<(&str, CopyMeta, &CopyPath, CopyReason)> = vec![
        (
            "symlink",
            with(|m| m.kind = K::Symlink),
            &bin,
            R::FileSymlink,
        ),
        (
            "directory",
            with(|m| m.kind = K::Directory),
            &bin,
            R::FileKind,
        ),
        ("other", with(|m| m.kind = K::Other), &bin, R::FileKind),
        (
            "uid 0 in a user test",
            with(|m| m.uid = 0),
            &bin,
            R::FileOwner,
        ),
        (
            "gid 0 in a user test",
            with(|m| m.gid = 0),
            &bin,
            R::FileOwner,
        ),
        ("0775", with(|m| m.mode = 0o100_775), &bin, R::FileMode),
        ("0757", with(|m| m.mode = 0o100_757), &bin, R::FileMode),
        ("04755", with(|m| m.mode = 0o104_755), &bin, R::FileMode),
        ("0700", with(|m| m.mode = 0o100_700), &bin, R::FileMode),
        ("lib 0755", with(|m| m.mode = 0o100_755), &lib, R::FileMode),
        ("bin 0644", with(|m| m.mode = 0o100_644), &bin, R::FileMode),
        ("nlink 2", with(|m| m.nlink = 2), &bin, R::FileLinks),
        ("nlink 0", with(|m| m.nlink = 0), &bin, R::FileLinks),
        ("acl", with(|m| m.acl = true), &bin, R::FileAcl),
        (
            "size cap + 1",
            with(|m| m.size = MAX_COPY_FILE + 1),
            &bin,
            R::FileSize,
        ),
    ];
    for (name, m, path, want) in rows {
        assert_eq!(check_file_meta(&m, path, ME), Err(want), "{name}");
        assert_eq!(want.area(), CopyArea::File);
    }
    assert_eq!(
        check_file_meta(&with(|m| m.size = MAX_COPY_FILE), &bin, ME),
        Ok(())
    );
    // Production owner: root:wheel passes, the user is refused.
    let root = meta(K::Regular, 0, 0, 0o100_755);
    assert_eq!(check_file_meta(&root, &bin, Expect::ROOT), Ok(()));
    assert_eq!(
        check_file_meta(&ok_bin, &bin, Expect::ROOT),
        Err(R::FileOwner)
    );
}

/// The manifest rule, one row per shape.
#[test]
fn manifest_rule_rows() {
    use CopyReason as R;
    use FileKind as K;
    let ok = meta(K::Regular, 501, 20, 0o100_644);
    assert_eq!(check_manifest_meta(&ok, ME), Ok(()));
    let with = |f: fn(&mut CopyMeta)| {
        let mut m = ok;
        f(&mut m);
        m
    };
    let rows = [
        ("dir", with(|m| m.kind = K::Directory), R::ManifestKind),
        ("symlink", with(|m| m.kind = K::Symlink), R::ManifestKind),
        ("other uid", with(|m| m.uid = 502), R::ManifestOwner),
        ("other gid", with(|m| m.gid = 0), R::ManifestOwner),
        ("0664", with(|m| m.mode = 0o100_664), R::ManifestMode),
        ("0646", with(|m| m.mode = 0o100_646), R::ManifestMode),
        ("0600", with(|m| m.mode = 0o100_600), R::ManifestMode),
        ("0755", with(|m| m.mode = 0o100_755), R::ManifestMode),
        ("nlink 2", with(|m| m.nlink = 2), R::ManifestLinks),
        ("acl", with(|m| m.acl = true), R::ManifestAcl),
        ("size", with(|m| m.size = 64 * 1024 + 1), R::ManifestSize),
    ];
    for (name, m, want) in rows {
        assert_eq!(check_manifest_meta(&m, ME), Err(want), "{name}");
        assert_eq!(want.area(), CopyArea::Manifest);
    }
    assert_eq!(
        check_manifest_meta(&with(|m| m.size = 64 * 1024), ME),
        Ok(())
    );
}

/// The directory rules (chain and copy directories), one row per shape.
#[test]
fn dir_rule_rows() {
    use CopyReason as R;
    use FileKind as K;
    let ok = meta(K::Directory, 501, 0, 0o040_755);
    assert_eq!(check_chain_meta(&ok, ME), Ok(()));
    assert_eq!(check_dir_meta(&ok, ME), Ok(()));
    // The sticky bit of /Library/PrivilegedHelperTools (drwxr-xr-t) passes.
    let sticky = meta(K::Directory, 0, 0, 0o041_755);
    assert_eq!(check_chain_meta(&sticky, Expect::ROOT), Ok(()));
    let with = |f: fn(&mut CopyMeta)| {
        let mut m = ok;
        f(&mut m);
        m
    };
    let rows = [
        (
            "file",
            with(|m| m.kind = K::Regular),
            R::ChainKind,
            R::DirKind,
        ),
        (
            "symlink",
            with(|m| m.kind = K::Symlink),
            R::ChainKind,
            R::DirKind,
        ),
        (
            "other",
            with(|m| m.kind = K::Other),
            R::ChainKind,
            R::DirKind,
        ),
        ("uid", with(|m| m.uid = 0), R::ChainOwner, R::DirOwner),
        (
            "0775",
            with(|m| m.mode = 0o040_775),
            R::ChainWritable,
            R::DirWritable,
        ),
        (
            "0757",
            with(|m| m.mode = 0o040_757),
            R::ChainWritable,
            R::DirWritable,
        ),
        (
            "0777",
            with(|m| m.mode = 0o040_777),
            R::ChainWritable,
            R::DirWritable,
        ),
        ("acl", with(|m| m.acl = true), R::ChainAcl, R::DirAcl),
    ];
    for (name, m, chain, dir) in rows {
        assert_eq!(check_chain_meta(&m, ME), Err(chain), "{name}");
        assert_eq!(check_dir_meta(&m, ME), Err(dir), "{name}");
        assert_eq!(chain.area(), CopyArea::Chain);
        assert_eq!(dir.area(), CopyArea::Dir);
    }
}

/// Listings pass only listed names; a test-defined name is refused (rule 5).
#[test]
fn listing_rule() {
    let allowed = ["a.dylib", "b.dylib"];
    assert_eq!(check_listing(&[".", "..", "a.dylib"], &allowed), Ok(()));
    assert_eq!(check_listing::<&str>(&[], &allowed), Ok(()));
    for extra in ["zz-test-defined.dylib", "A.dylib", "a.dylib ", ""] {
        assert_eq!(
            check_listing(&["a.dylib", extra], &allowed),
            Err(CopyReason::Unlisted),
            "{extra:?}"
        );
    }
    assert_eq!(
        check_listing(&ROOT_ENTRIES, &ROOT_ENTRIES),
        Ok(()),
        "the root layout"
    );
}

/// Labels: unique, `snake_case`; constants as the task states.
#[test]
fn reason_labels_and_constants() {
    let mut labels: Vec<&str> = CopyReason::ALL.iter().map(|r| r.as_str()).collect();
    assert!(
        labels
            .iter()
            .all(|l| l.bytes().all(|b| b.is_ascii_lowercase() || b == b'_'))
    );
    labels.sort_unstable();
    let n = labels.len();
    labels.dedup();
    assert_eq!(labels.len(), n);
    assert_eq!(CopyReason::HashMismatch.to_string(), "hash_mismatch");
    assert_eq!(CopyArea::Dir.as_str(), "dir");
    assert_eq!(COPY_CHECK_DEADLINE, Duration::from_secs(5));
    assert_eq!(MAX_STALLED_CHECKS, 4);
    assert_eq!(MAX_COPY_FILE, 64 * 1024 * 1024);
    assert_eq!(MAX_MANIFEST, 64 * 1024);
    assert_eq!(MAX_LIBS, 253);
    assert_eq!(CopyPath::Openconnect.to_string(), "bin/openconnect");
}

/// T6 (task 031.02, G3): `etc/gnutls-config` is a required data path of mode 0644; the required
/// list is exactly four paths; any other `etc/` name stays outside the closed list.
#[test]
fn gnutls_config_is_a_required_data_path() {
    let p = CopyPath::parse("etc/gnutls-config").unwrap();
    assert_eq!(p, CopyPath::GnutlsConfig);
    assert_eq!(p.mode(), 0o644);
    assert_eq!(p.dir(), "etc");
    assert_eq!(p.rel(), "etc/gnutls-config");
    assert_eq!(
        CopyPath::REQUIRED,
        [
            CopyPath::Openconnect,
            CopyPath::GnutlsConfig,
            CopyPath::VpncScript,
            CopyPath::VpncWrapper,
        ]
    );
    for other in [
        "etc/cert.pem",
        "etc/gnutls",
        "etc/config",
        "etc/gnutls-config/x",
    ] {
        assert_eq!(
            CopyPath::parse(other),
            Err(ManifestError::BadPath),
            "{other}"
        );
    }
    let old = format!("{HF}  bin/openconnect\n{H0}  etc/vpnc-script\n{HA}  etc/vpnc-wrapper\n");
    assert_eq!(
        Manifest::parse(old.as_bytes()),
        Err(ManifestError::MissingRequired)
    );
}
