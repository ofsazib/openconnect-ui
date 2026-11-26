//! Task 019 T1–T8, T52, T53: RFC 6238 vectors, the answer plan, the input parser, the stored
//! record and the HMAC truncation.

use std::time::Duration;

use secrecy::{ExposeSecret, SecretBox};

use super::record::{self, MAX_RECORD_BYTES};
use super::*;
use crate::credentials::CredentialError;
use crate::ipc::otp::check_code;

const SHA1_KEY: &[u8] = b"12345678901234567890";
const SHA256_KEY: &[u8] = b"12345678901234567890123456789012";
const SHA512_KEY: &[u8] = b"1234567890123456789012345678901234567890123456789012345678901234";
const B32: &str = "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ";
const TIMES: [u64; 6] = [
    59,
    1_111_111_109,
    1_111_111_111,
    1_234_567_890,
    2_000_000_000,
    20_000_000_000,
];

fn secret(key: &[u8], algorithm: Algorithm, digits: Digits) -> TotpSecret {
    TotpSecret::new(SecretBox::new(Box::new(key.to_vec())), algorithm, digits)
}

fn code(s: &TotpSecret, t: u64) -> String {
    code_at(s, counter_at(t)).expose_secret().to_owned()
}

fn code_for(s: &TotpSecret, counter: u64) -> String {
    code_at(s, counter).expose_secret().to_owned()
}

fn key_of(s: &TotpSecret) -> Vec<u8> {
    s.key().to_vec()
}

/// T1: the RFC 6238 appendix B vectors, 8 digits.
#[test]
fn rfc6238_vectors_8_digits() {
    let rows = [
        (
            SHA1_KEY,
            Algorithm::Sha1,
            [
                "94287082", "07081804", "14050471", "89005924", "69279037", "65353130",
            ],
        ),
        (
            SHA256_KEY,
            Algorithm::Sha256,
            [
                "46119246", "68084774", "67062674", "91819424", "90698825", "77737706",
            ],
        ),
        (
            SHA512_KEY,
            Algorithm::Sha512,
            [
                "90693936", "25091201", "99943326", "93441116", "38618901", "47863826",
            ],
        ),
    ];
    for (key, algorithm, want) in rows {
        let s = secret(key, algorithm, Digits::Eight);
        for (t, w) in TIMES.iter().zip(want) {
            assert_eq!(code(&s, *t), w, "{algorithm:?} T={t}");
        }
    }
}

/// T2: 6-digit truncation keeps the leading zeros; every code passes 018's code rule.
#[test]
fn six_digit_truncation() {
    let s = secret(SHA1_KEY, Algorithm::Sha1, Digits::Six);
    let want = ["287082", "081804", "050471", "005924", "279037", "353130"];
    for (t, w) in TIMES.iter().zip(want) {
        let c = code_at(&s, counter_at(*t));
        assert_eq!(c.expose_secret(), w, "T={t}");
        assert_eq!(c.expose_secret().len(), 6);
        assert_eq!(check_code(c.expose_secret().as_bytes()), Ok(()));
        assert_eq!(format!("{c:?}"), "OtpCode([REDACTED])");
    }
}

/// T3: the answer plan's boundaries (D13) and the counter.
#[test]
fn plan_answer_boundaries() {
    let base: u64 = 1_234_567_890_000; // a period start (counter 41152263)
    let c = 41_152_263;
    let rows = [
        (0, 0, c),
        (26_999, 0, c),
        (27_000, 0, c),
        (27_001, 2999, c + 1),
        (28_000, 2000, c + 1),
        (29_999, 1, c + 1),
        (30_000, 0, c + 1),
    ];
    for (into, wait, counter) in rows {
        assert_eq!(
            plan_answer(base + into),
            AnswerPlan {
                wait: Duration::from_millis(wait),
                counter
            },
            "{into}"
        );
    }
    assert_eq!(counter_at(59), 1);
    assert_eq!(counter_at(1_111_111_109), 37_037_036);
    assert_eq!(counter_at(1_111_111_111), 37_037_037);
    assert_eq!(
        plan_answer(0),
        AnswerPlan {
            wait: Duration::ZERO,
            counter: 0
        }
    );
}

/// The key, algorithm and digits a form must give.
type Want = (Vec<u8>, Algorithm, Digits);

/// T4: every accepted form gives the right key and parameters.
#[test]
fn accepted_forms() {
    let k128 = "A".repeat(128);
    let k16 = "GEZDGNBVGY3TQOJQ";
    let padded_1024 = format!("{B32}{}", " ".repeat(1024 - B32.len()));
    let sha1 = (SHA1_KEY.to_vec(), Algorithm::Sha1, Digits::Six);
    let rows: Vec<(String, Want)> = vec![
        (B32.to_owned(), sha1.clone()),
        (B32.to_lowercase(), sha1.clone()),
        (
            "GEZD GNBV GY3T QOJQ GEZD GNBV GY3T QOJQ".to_owned(),
            sha1.clone(),
        ),
        (
            "GEZD-GNBV-GY3T-QOJQ-GEZD-GNBV-GY3T-QOJQ".to_owned(),
            sha1.clone(),
        ),
        (format!("{B32}===="), sha1.clone()),
        (format!("  {B32}\r\n"), sha1.clone()),
        (format!("\t{B32}\n"), sha1.clone()),
        (padded_1024, sha1.clone()),
        (
            k16.to_owned(),
            (b"1234567890".to_vec(), Algorithm::Sha1, Digits::Six),
        ),
        (k128.clone(), (vec![0u8; 80], Algorithm::Sha1, Digits::Six)),
        (
            format!("otpauth://totp/ACME%3Aalice%40example.test?secret={B32}&issuer=ACME"),
            sha1.clone(),
        ),
        (format!("otpauth://totp/x?secret={B32}===="), sha1.clone()),
        (format!("otpauth://totp/?secret={B32}"), sha1.clone()),
        (
            format!("otpauth://totp/x?secret={B32}&algorithm=SHA1&digits=6&period=30"),
            sha1.clone(),
        ),
        (
            format!("otpauth://totp/x?period=30&digits=6&secret={B32}&algorithm=SHA1"),
            sha1.clone(),
        ),
        (
            format!("otpauth://totp/x?digits=6&algorithm=SHA1&period=30&secret={B32}"),
            sha1.clone(),
        ),
        (
            format!("otpauth://totp/x?secret={B32}&algorithm=sha1"),
            sha1.clone(),
        ),
        (
            format!("otpauth://totp/x?secret={B32}&algorithm=SHA256&digits=8"),
            (SHA1_KEY.to_vec(), Algorithm::Sha256, Digits::Eight),
        ),
        (
            format!("otpauth://totp/x?secret={B32}&algorithm=Sha512"),
            (SHA1_KEY.to_vec(), Algorithm::Sha512, Digits::Six),
        ),
        (
            format!("otpauth://totp/x?secret={B32}&issuer=a=b"),
            sha1.clone(),
        ),
        (format!("otpauth://TOTP/x?secret={B32}"), sha1.clone()),
        (format!("OTPAUTH://totp/x?secret={B32}"), sha1),
    ];
    for (input, (key, algorithm, digits)) in rows {
        let s = parse_input(&input).unwrap_or_else(|e| panic!("{input:?}: {e:?}"));
        assert_eq!(key_of(&s), key, "{input:?}");
        assert_eq!(s.algorithm(), algorithm, "{input:?}");
        assert_eq!(s.digits(), digits, "{input:?}");
    }
}

/// T5: every refused form gives its error, whose texts hold none of the input.
#[test]
#[allow(clippy::too_many_lines, reason = "one table of refused forms")]
fn refused_forms() {
    use TotpInputError as E;
    let planted = "PLANTEDKEYQQQQQQ";
    let rows: Vec<(String, E)> = vec![
        (format!("otpauth://hotp/x?secret={planted}"), E::Hotp),
        (format!("http://{planted}"), E::NotSupportedLink),
        (format!("test-only-scheme://{planted}"), E::NotSupportedLink),
        ("otpauth://totp/x?secret=A".to_owned(), E::KeyTooShort),
        (planted[..15].to_owned(), E::KeyTooShort),
        ("A".repeat(129), E::KeyTooLong),
        (format!("{planted}{}", "Q".repeat(10 * 1024)), E::TooLong),
        (format!("{B32}{}", " ".repeat(1025 - B32.len())), E::TooLong),
        (
            format!("otpauth://totp/x?secret={B32}&secret={planted}"),
            E::Duplicate,
        ),
        (
            format!("otpauth://totp/x?secret={planted}&digits=8&digits=6"),
            E::Duplicate,
        ),
        (
            format!("otpauth://totp/x?secret={planted}&issuer=a&issuer=b"),
            E::Duplicate,
        ),
        (
            format!("otpauth://totp/x?secret={planted}&algorithm=SHA3"),
            E::BadAlgorithm,
        ),
        (
            format!("otpauth://totp/x?secret={planted}&algorithm=MD5"),
            E::BadAlgorithm,
        ),
        (
            format!("otpauth://totp/x?secret={planted}&digits=7"),
            E::BadDigits,
        ),
        (
            format!("otpauth://totp/x?secret={planted}&digits=06"),
            E::BadDigits,
        ),
        (
            format!("otpauth://totp/x?secret={planted}&period=60"),
            E::BadPeriod,
        ),
        (
            format!("otpauth://totp/x?secret={planted}&period=030"),
            E::BadPeriod,
        ),
        (
            format!("otpauth://totp/{planted}?issuer=x"),
            E::MissingSecret,
        ),
        (format!("otpauth://totp/{planted}"), E::MissingSecret),
        (format!("{planted}0"), E::BadBase32),
        (format!("{planted}1"), E::BadBase32),
        (format!("{planted}8"), E::BadBase32),
        (format!("{planted}!"), E::BadBase32),
        (format!("{planted}%3D"), E::BadBase32),
        ("PLANTED=KEYQQQQQQQ".to_owned(), E::BadBase32),
        (format!("otpauth://totp/x?secret=={planted}"), E::BadBase32),
        (
            format!("otpauth://totp/x?secret={planted}%3D"),
            E::BadBase32,
        ),
        (format!("{planted}Q"), E::BadBase32),
        (String::new(), E::Empty),
        ("  \n".to_owned(), E::Empty),
        ("otpauth://totp".to_owned(), E::BadLink),
        (format!("otpauth://foo/x?secret={planted}"), E::NotTotp),
        (format!("otpauth://totp/x?secret={planted}&&"), E::BadQuery),
        (format!("otpauth://totp/x?secret={planted}&"), E::BadQuery),
        ("otpauth://totp/x?secret".to_owned(), E::BadQuery),
        (
            format!("otpauth://totp/x?secret={planted}&image=x"),
            E::UnknownParameter,
        ),
        (
            format!("otpauth://totp/x?secret={planted}&TESTONLY=1"),
            E::UnknownParameter,
        ),
        (
            format!("otpauth://totp/x?Secret={planted}"),
            E::UnknownParameter,
        ),
    ];
    for (input, want) in rows {
        let got = parse_input(&input).map(drop);
        assert_eq!(got, Err(want), "{input:.60}");
        let texts = [
            want.to_string(),
            format!("{want:?}"),
            crate::settings_model::text::totp_text(want).to_owned(),
        ];
        for text in texts {
            assert!(!text.contains("PLANTED"), "{text}");
            for source in [planted, B32] {
                for w in source.as_bytes().windows(6) {
                    let w = std::str::from_utf8(w).unwrap();
                    assert!(!text.contains(w), "{text} holds {w}");
                }
            }
        }
    }
}

/// T6: `Debug` hides the key.
#[test]
fn secret_debug_redacted() {
    let s = parse_input("PLANTEDKEYQQQQQQ").unwrap();
    assert_eq!(format!("{s:?}"), "TotpSecret([REDACTED])");
    assert_eq!(format!("{s:#?}"), "TotpSecret([REDACTED])");
}

/// T7: the record round trip, its exact shape and its refusals.
#[test]
fn record_roundtrip_and_refusals() {
    let s = parse_input(&format!(
        "otpauth://totp/x?secret={B32}&algorithm=SHA256&digits=8"
    ))
    .unwrap();
    let bytes = record::encode(&s).unwrap();
    assert_eq!(
        std::str::from_utf8(&bytes).unwrap(),
        format!(r#"{{"v":1,"secret":"{B32}","algorithm":"SHA256","digits":8}}"#)
    );
    let back = record::decode(&bytes).unwrap();
    assert_eq!(back.algorithm(), Algorithm::Sha256);
    assert_eq!(back.digits(), Digits::Eight);
    for c in [0, 1, 41_152_263] {
        assert_eq!(
            code_at(&back, c).expose_secret(),
            code_at(&s, c).expose_secret()
        );
    }
    let long = format!(
        r#"{{"v":1,"secret":"{B32}","algorithm":"SHA1","digits":6}}{}"#,
        " ".repeat(MAX_RECORD_BYTES)
    );
    let bad: Vec<Vec<u8>> = vec![
        format!(r#"{{"v":2,"secret":"{B32}","algorithm":"SHA1","digits":6}}"#).into_bytes(),
        format!(r#"{{"v":1,"secret":"{B32}","algorithm":"SHA1","digits":6,"x":1}}"#).into_bytes(),
        format!(r#"{{"v":1,"secret":"{B32}","algorithm":"SHA1"}}"#).into_bytes(),
        format!(r#"{{"v":1,"secret":"{B32}","algorithm":"SHA1","digits":7}}"#).into_bytes(),
        format!(r#"{{"v":1,"secret":"{B32}","algorithm":"MD5","digits":6}}"#).into_bytes(),
        format!(r#"{{"v":1,"secret":"{B32}","algorithm":"sha1","digits":6}}"#).into_bytes(),
        format!(r#"{{"v":1,"secret":"{B32}====","algorithm":"SHA1","digits":6}}"#).into_bytes(),
        format!(
            r#"{{"v":1,"secret":"{}","algorithm":"SHA1","digits":6}}"#,
            &B32[..15]
        )
        .into_bytes(),
        long.into_bytes(),
        vec![0xff, 0xfe, b'{'],
        b"not json".to_vec(),
    ];
    for b in bad {
        assert_eq!(
            record::decode(&b).map(drop),
            Err(CredentialError::InvalidTotp),
            "{}",
            String::from_utf8_lossy(&b)
        );
    }
}

/// T8: the record buffer is never reallocated (no stray copy of the key text).
#[test]
fn encode_never_grows() {
    let s = parse_input(&"A".repeat(128)).unwrap();
    let bytes = record::encode(&s).unwrap();
    assert_eq!(bytes.capacity(), MAX_RECORD_BYTES);
    assert!(bytes.len() < MAX_RECORD_BYTES);
}

/// T7 (fix round 2, Guard G3): `decode` accepts only the bytes `encode` writes. Every other
/// spelling of a valid record is refused: the JSON array form (serde's derived `visit_seq`), a
/// `\u` escape, a lower-case secret, surrounding whitespace, spaces inside, another key order and
/// a padded secret; plus a construct defined here (a record nested in an object).
#[test]
fn record_refuses_non_canonical_forms() {
    let canonical = format!(r#"{{"v":1,"secret":"{B32}","algorithm":"SHA1","digits":6}}"#);
    assert!(record::decode(canonical.as_bytes()).is_ok());
    let tail = &B32[1..];
    let lower = B32.to_lowercase();
    let rows = [
        format!(r#"[1,"{B32}","SHA1",6]"#),
        format!(r#" [ 1 , "{B32}" , "SHA256" , 8 ] "#),
        format!(r#"[1,"{B32}","SHA256",8]"#),
        format!(r#"{{"v":1,"secret":"\u0047{tail}","algorithm":"SHA1","digits":6}}"#),
        format!(r#"{{"v":1,"secret":"{B32}","algorithm":"\u0053HA1","digits":6}}"#),
        format!(r#"{{"v":1,"secret":"{lower}","algorithm":"SHA1","digits":6}}"#),
        format!("{canonical}   \n"),
        format!(" {canonical}"),
        format!(r#"{{ "v": 1, "secret": "{B32}", "algorithm": "SHA1", "digits": 6 }}"#),
        format!(r#"{{"secret":"{B32}","v":1,"algorithm":"SHA1","digits":6}}"#),
        format!(r#"{{"v":1,"secret":"{B32}","digits":6,"algorithm":"SHA1"}}"#),
        format!(r#"{{"v":1,"secret":"{B32}","algorithm":"SHA1","digits":6,"v":1}}"#),
        format!(r#"{{"v":1,"v":1,"secret":"{B32}","algorithm":"SHA1","digits":6}}"#),
        format!(r#"{{"v":1,"secret":"{B32}","algorithm":"SHA1","digits":6}}[]"#),
        format!(r#"{{"r":{canonical}}}"#),
        format!(r#"{{"v":1,"secret":"{B32}","algorithm":"SHA1","digits":6.0}}"#),
        format!(r#"{{"v":1,"secret":"{B32}","algorithm":"SHA1","digits":06}}"#),
        // Round-1 sibling rows (r2 F1).
        format!(r#"[1,"{B32}","SHA1",6,7]"#),
        format!(r#"[1,"{B32}","SHA1"]"#),
        format!(r#"[2,"{B32}","SHA1",6]"#),
        format!(r#"{{"v":"1","secret":"{B32}","algorithm":"SHA1","digits":6}}"#),
        format!(r#"{{"v":1,"secret":"{B32}","algorithm":"SHA1","digits":"6"}}"#),
        format!(r#"{{"v":true,"secret":"{B32}","algorithm":"SHA1","digits":6}}"#),
        format!(r#"{{"v":257,"secret":"{B32}","algorithm":"SHA1","digits":6}}"#),
        format!(r#"{{"v":1.0,"secret":"{B32}","algorithm":"SHA1","digits":6}}"#),
        r#"{"v":1,"secret":null,"algorithm":"SHA1","digits":6}"#.to_owned(),
        format!(r#"{{"v":1,"secret":["{B32}"],"algorithm":"SHA1","digits":6}}"#),
        format!(r#"{{"v":1,"secret":"{B32}","secret":"{B32}","algorithm":"SHA1","digits":6}}"#),
        format!(r#"{{"v":1,"secret":"{B32}","algorithm":"SHA1","digits":262}}"#),
        format!(
            r#"{{"v":1,"secret":"{} {}","algorithm":"SHA1","digits":6}}"#,
            &B32[..16],
            &B32[16..]
        ),
        format!("{canonical}{canonical}"),
        String::new(),
    ];
    for raw in rows {
        assert_eq!(
            record::decode(raw.as_bytes()).map(drop),
            Err(CredentialError::InvalidTotp),
            "{raw}"
        );
    }
}

/// T53 (fix round 2): the truncation reads RFC 4226 §5.4's example and zeroizes the HMAC output.
#[test]
fn truncation_wipes_the_output() {
    let mut out = [
        0x1f, 0x86, 0x98, 0x69, 0x0e, 0x02, 0xca, 0x16, 0x61, 0x85, 0x50, 0xef, 0x7f, 0x19, 0xda,
        0x8e, 0x94, 0x5b, 0x55, 0x5a,
    ];
    assert_eq!(truncate_and_wipe(&mut out), 0x50ef_7f19);
    assert_eq!(out, [0u8; 20]);
    let mut long = [0xffu8; 64];
    assert_eq!(truncate_and_wipe(&mut long), 0x7fff_ffff);
    assert_eq!(long, [0u8; 64]);
}

proptest::proptest! {
    /// T52 (fix round 2, F3): `decode(encode(s))` keeps the key, algorithm, digits and codes of
    /// every key of 10–80 bytes × the 3 algorithms × the 2 digit counts.
    #[test]
    fn prop_record_round_trip(
        key in proptest::collection::vec(proptest::prelude::any::<u8>(), 10..=80),
        alg in 0usize..3,
        eight in proptest::prelude::any::<bool>(),
        counter in proptest::prelude::any::<u64>(),
    ) {
        let algorithm = [Algorithm::Sha1, Algorithm::Sha256, Algorithm::Sha512][alg];
        let digits = if eight { Digits::Eight } else { Digits::Six };
        let s = secret(&key, algorithm, digits);
        let bytes = record::encode(&s).unwrap();
        let back = record::decode(&bytes).unwrap();
        proptest::prop_assert_eq!(back.algorithm(), algorithm);
        proptest::prop_assert_eq!(back.digits(), digits);
        proptest::prop_assert_eq!(key_of(&back), key);
        proptest::prop_assert_eq!(code_for(&back, counter), code_for(&s, counter));
    }
}
