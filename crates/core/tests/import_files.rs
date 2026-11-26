//! Task 033 T45–T46: reading a chosen file and the Cisco profile folders.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code: a failed unwrap is a failed test"
)]

use std::fs;
use std::io::ErrorKind;
use std::os::unix::fs::{PermissionsExt as _, symlink};
use std::path::Path;

use ocui_core::import::files::{find_cisco_in, read_source, read_xml_file};
use ocui_core::import::{
    ImportError, ImportSource, Item, MAX_DIR_FILES, MAX_XML_BYTES, PastedText, Shown, Why,
};

fn profile(name: &str) -> String {
    format!(
        "<AnyConnectProfile><ServerList><HostEntry><HostName>{name}</HostName>\
         <HostAddress>{name}.example.com</HostAddress></HostEntry></ServerList></AnyConnectProfile>"
    )
}

fn names(r: &ocui_core::import::ImportReport) -> Vec<String> {
    r.candidates()
        .iter()
        .map(|c| c.input().name.clone())
        .collect()
}

/// T45: a chosen file's limits.
#[test]
fn read_xml_file_limits() {
    let dir = tempfile::tempdir().unwrap();
    let ok = dir.path().join("ok.xml");
    fs::write(&ok, profile("a")).unwrap();
    assert_eq!(names(&read_xml_file(&ok).unwrap()), ["a"]);
    let big = dir.path().join("big.xml");
    let f = fs::File::create(&big).unwrap();
    f.set_len(u64::try_from(MAX_XML_BYTES).unwrap() + 1)
        .unwrap();
    assert_eq!(read_xml_file(&big), Err(ImportError::TooLarge));
    f.set_len(2 * 1024 * 1024 * 1024).unwrap();
    assert_eq!(read_xml_file(&big), Err(ImportError::TooLarge));
    assert_eq!(read_xml_file(dir.path()), Err(ImportError::NotRegularFile));
    assert_eq!(
        read_xml_file(&dir.path().join("missing.xml")),
        Err(ImportError::Io(ErrorKind::NotFound))
    );
    assert_eq!(names(&read_source(&ImportSource::File(ok)).unwrap()), ["a"]);
    let pasted = ImportSource::Text(PastedText::new("openconnect vpn.example.com"));
    assert_eq!(names(&read_source(&pasted).unwrap()), ["vpn.example.com"]);
}

fn write(dir: &Path, name: &str, body: &str) {
    fs::write(dir.join(name), body).unwrap();
}

/// T46 (§4c OS states, D16): the Cisco folders.
#[test]
fn find_in_cisco_folders() {
    let root = tempfile::tempdir().unwrap();
    let a = root.path().join("a");
    let b = root.path().join("b");
    let missing = root.path().join("missing");
    assert_eq!(
        find_cisco_in(&[&missing, &root.path().join("missing2")]),
        Err(ImportError::NoCiscoProfiles)
    );
    fs::create_dir(&a).unwrap();
    assert_eq!(
        find_cisco_in(&[&a, &missing]),
        Err(ImportError::NoCiscoProfiles)
    );
    write(&a, "c.txt", &profile("txt"));
    assert_eq!(find_cisco_in(&[&a]), Err(ImportError::NoCiscoProfiles));
    write(&a, "b1.xml", &profile("b1"));
    write(&a, "B2.XML", &profile("b2"));
    fs::create_dir(a.join("d.xml")).unwrap();
    write(root.path(), "target.xml", &profile("linked"));
    symlink(root.path().join("target.xml"), a.join("e.xml")).unwrap();
    let r = find_cisco_in(&[&a]).unwrap();
    assert_eq!(names(&r), ["b2", "b1"]);
    write(&a, "bad.xml", "<!DOCTYPE x><AnyConnectProfile/>");
    let r = find_cisco_in(&[&a]).unwrap();
    assert_eq!(
        r.not_imported()
            .iter()
            .map(|n| (n.item.clone(), n.why))
            .collect::<Vec<_>>(),
        [(
            Item::File(Shown::new("bad.xml")),
            Why::FileRefused(ImportError::Dtd)
        )]
    );
    fs::create_dir(&b).unwrap();
    write(&b, "same.xml", &profile("b1"));
    let r = find_cisco_in(&[&a, &b]).unwrap();
    assert_eq!(names(&r), ["b2", "b1"]);
    assert!(
        r.not_imported()
            .iter()
            .any(|n| n.item == Item::Entry(Shown::new("b1")) && n.why == Why::Duplicate)
    );
    fs::set_permissions(&b, fs::Permissions::from_mode(0o000)).unwrap();
    let locked = find_cisco_in(&[&b]);
    fs::set_permissions(&b, fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(locked, Err(ImportError::NoCiscoProfiles));
    let many = root.path().join("many");
    fs::create_dir(&many).unwrap();
    for i in 0..=MAX_DIR_FILES {
        write(
            &many,
            &format!("f{i:02}.xml"),
            &profile(&format!("m{i:02}")),
        );
    }
    let r = find_cisco_in(&[&many]).unwrap();
    assert_eq!(r.candidates().len(), MAX_DIR_FILES);
    assert_eq!(names(&r).last().unwrap(), "m31");
}
