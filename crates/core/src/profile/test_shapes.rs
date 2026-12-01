//! The refused-shape tables of task 001 §8b (T02, T03, T05, T07, T09), shared by the
//! constructor tests and the file-load test T33 (`codec_tests.rs`), so both run the same rows.

use super::field::{Field, Reason};
use super::options::PIN_PREFIX;
use super::server_url::MAX_SERVER_URL_BYTES;

/// Control characters each text field refuses (T02): C0, DEL, C1.
pub const CONTROL_CHARS: [char; 8] = ['\0', '\n', '\r', '\t', '\x1b', '\x7f', '\u{85}', '\u{9f}'];

/// Values `username` and `auth_group` refuse for their leading `-` (T03).
pub const LEADING_DASH: [&str; 2] = ["-x", "--authgroup=x"];

/// `protocol` values outside the closed list (T05).
pub const REFUSED_PROTOCOLS: [&str; 5] =
    ["ANYCONNECT", "openvpn", "", "anyconnect ", "zz-test-proto"];

/// Refused server URLs and their reason (T09).
#[allow(clippy::enum_glob_use, reason = "a table of reasons")]
pub const REFUSED_URLS: &[(&str, Reason)] = {
    use Reason::*;
    &[
        ("http://h", Scheme),
        ("file:///etc/passwd", Scheme),
        ("javascript:alert(1)", BadPort),
        ("javascript://h", Scheme),
        ("zzq-test-scheme://h", Scheme),
        ("user:pw@h", UserInfo),
        ("https://h:443@evil", UserInfo),
        ("h?x=1", Query),
        ("h#f", Fragment),
        ("h\n--script=/tmp/x", ControlChar),
        (" h", Whitespace),
        ("h ", Whitespace),
        ("h/a b", Whitespace),
        ("h\u{a0}", Whitespace),
        ("-h", LeadingDash),
        ("https://:443", EmptyHost),
        ("https://", EmptyHost),
        ("", EmptyHost),
        (":443", EmptyHost),
        ("https://[::1", UnclosedBracket),
        ("h\0", ControlChar),
        ("h:0", BadPort),
        ("h:65536", BadPort),
        ("h:", BadPort),
        ("h:+1", BadPort),
        ("h:123456", BadPort),
        ("h:-1", BadPort),
        ("::1", BadHost),
        ("h.", BadHost),
        ("1.2.3", BadHost),
        ("999.1.1.1", BadHost),
        ("01.2.3.4", BadHost),
        ("a.-b", BadHost),
        ("a.b-", BadHost),
        ("zz_test_host", BadHost),
        ("h%2f..", BadHost),
        ("xn--zz.example", BadHost),
        ("[fe80::1%en0]", BadHost),
        ("[::1]x", BadHost),
        ("[not-v6]", BadHost),
        ("h\\x", BadHost),
        ("https://-h", BadHost),
        ("h/a%zz", BadPath),
        ("h/a%2", BadPath),
        ("h/a;b", BadPath),
        ("h/é", BadPath),
        ("h/a:b", BadPath),
        ("h/a@b", BadPath),
    ]
};

/// Refused server URLs built at run time (T09): a 64-byte label, a host over 253 bytes, a stored
/// form of 2049 bytes.
pub fn refused_long_urls() -> Vec<(String, Reason)> {
    vec![
        (format!("{}.example", "a".repeat(64)), Reason::BadHost),
        (
            format!("{}.example", vec!["a".repeat(60); 5].join(".")),
            Reason::BadHost,
        ),
        (
            format!(
                "https://h.example/{}",
                "a".repeat(MAX_SERVER_URL_BYTES - 17)
            ),
            Reason::TooLong,
        ),
    ]
}

/// A valid fingerprint body: 42 base64 chars then `A` (value 0).
pub fn fingerprint_data() -> String {
    format!("{}A", &"abcdefghij".repeat(5)[..42])
}

/// Refused `server_fingerprint` values (T07), each `BadFormat`.
pub fn refused_fingerprints() -> Vec<String> {
    let data = fingerprint_data();
    let hex = "ab".repeat(32);
    vec![
        format!("{PIN_PREFIX}{}=", &data[..41]), // 41 data chars
        format!("{PIN_PREFIX}{data}A="),         // 45 chars
        format!("sha1:{data}="),
        format!("sha256:{hex}"),
        format!("{PIN_PREFIX}{}-A=", &data[..41]), // URL-safe '-'
        format!("{PIN_PREFIX}{}_A=", &data[..41]), // URL-safe '_'
        format!("{PIN_PREFIX}{data}A"),            // no padding, 44 chars
        format!("{PIN_PREFIX}{}*A=", &data[..41]), // non-base64
        format!("PIN-SHA256:{data}="),
        format!("{PIN_PREFIX}{}A==", &data[..41]), // '==' ending
        format!("{PIN_PREFIX}{}B=", &data[..42]),  // non-canonical last char
        format!("{PIN_PREFIX}{}/=", &data[..42]),  // non-canonical last char
        String::new(),
        PIN_PREFIX.to_owned(),
    ]
}

/// Every refused shape above as `(field, value, reason)` — what T33 writes into a file.
pub fn refused_field_shapes() -> Vec<(Field, String, Reason)> {
    let mut rows = Vec::new();
    for field in [Field::Name, Field::Username, Field::AuthGroup] {
        for c in CONTROL_CHARS {
            rows.push((field, format!("ab{c}cd"), Reason::ControlChar));
        }
    }
    for field in [Field::Username, Field::AuthGroup] {
        for v in LEADING_DASH {
            rows.push((field, v.to_owned(), Reason::LeadingDash));
        }
    }
    for v in REFUSED_PROTOCOLS {
        rows.push((Field::Protocol, v.to_owned(), Reason::NotInList));
    }
    for v in refused_fingerprints() {
        rows.push((Field::ServerFingerprint, v, Reason::BadFormat));
    }
    for (v, r) in REFUSED_URLS {
        rows.push((Field::ServerUrl, (*v).to_owned(), *r));
    }
    for (v, r) in refused_long_urls() {
        rows.push((Field::ServerUrl, v, r));
    }
    rows
}
