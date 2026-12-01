//! The openconnect argument builder.
//!
//! [`build`] turns a Profile's validated fields into openconnect's argv, in this order, and with
//! no other token (closed list):
//!
//! ```text
//! --protocol=<p>  --user=<username>  [--authgroup=<g>]
//! (--passwd-on-stdin --printcookie | --cookie-on-stdin --non-inter | --non-inter, for AuthInput::None)
//! [--servercert=<the Profile's pin>] | --servercert=<PROBE_PIN> (AuthInput::None)
//! --no-system-trust
//! [--reconnect-timeout=<n>]  --external-browser=/usr/bin/false  --script=<pinned vpnc-wrapper>
//! --  <server URL>
//! ```
//!
//! Each value is joined to its flag in one token (`--user=<v>`), so a value can't become a
//! separate option; `--` keeps the URL positional. The inputs are 001's validated types only, and
//! [`AuthInput`] has no field, so the password or Session cookie can't reach argv: it goes to
//! openconnect's stdin (task 006). `--printcookie` (task 008, password runs only) makes openconnect
//! print the Session cookie it got as the first line of its stdout. [`AuthInput::None`] (task 013, the
//! fingerprint probe) emits no stdin flag and always `--servercert=`[`PROBE_PIN`], in place of the
//! Profile's own pin, so that run never passes the TLS check and openconnect prints the server's pin.
//! `--no-system-trust` is in every argv and `--cafile` in none (task 031.02): openconnect 9.21
//! checks `--servercert` only when the CA check fails, so with no CA trusted the Profile's pin (or
//! the probe's never-matching pin) decides every TLS session, and the probe prints the pin of
//! every server, CA-signed or not.
//! `--non-inter` is emitted for [`AuthInput::Cookie`] and [`AuthInput::None`] only: a password run
//! answers one form field on stdin (task 018).
//! `--script=` is the constant [`VPNC_WRAPPER`] and nothing else (task 025): the wrapper reads the
//! Profile's routing and DNS (task 026) from the `OCUI_*` environment the Helper sets, then runs
//! the pinned vpnc-script; no Profile field reaches that token.
//! `--external-browser=` is the constant [`EXTERNAL_BROWSER`] (`/usr/bin/false`) in every argv
//! (task 031, human ruling): openconnect 9.21 spawns its external browser (compiled-in default
//! `/usr/bin/open`) with a server-chosen URL when the gateway asks for `sso-v2-browser-mode`
//! `external`; with this token the root Helper's openconnect spawns `/usr/bin/false` instead, so
//! an external-browser SSO through the Helper fails (Known limit 17 of task 031).
//!
//! [`build_with_resolve`] (task 032, kill switch) adds one token before `--script=`:
//! `--resolve=<host>:<address>` (before `--external-browser=`), only when the server URL's host is a DNS name and an address
//! is given (the first gateway the kill switch passes; DNS is blocked while it is on). The host
//! is the validated server-URL host and the address a typed `IpAddr`.

use std::ffi::OsString;
use std::net::IpAddr;

use super::paths::VPNC_WRAPPER;
use crate::killswitch::ArmHost;
use crate::profile::ProfileFields;

/// Which secret openconnect reads on stdin. Carries no value: the secret itself never passes
/// through the builder.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum AuthInput {
    /// `--passwd-on-stdin --printcookie`: the VPN password; openconnect prints the Session cookie;
    /// no `--non-inter`, so openconnect can ask one more field (task 018).
    Password,
    /// `--cookie-on-stdin --non-inter`: a Session cookie.
    Cookie,
    /// No secret at all (the fingerprint probe, task 013): no stdin flag, and
    /// `--servercert=`[`PROBE_PIN`] in place of the Profile's pin.
    None,
}

impl AuthInput {
    /// Every variant.
    pub const ALL: [Self; 3] = [Self::Password, Self::Cookie, Self::None];
}

/// The never-matching pin of the fingerprint probe: `pin-sha256:` + 43 × `A` + `=` (a valid
/// base64 shape; no real key's SHA-256 is all zero bits in practice).
pub const PROBE_PIN: &str = "pin-sha256:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=";

/// The program openconnect gets as its external browser: `/usr/bin/false` (SIP-protected, exits
/// 1, opens nothing). See the module docs.
pub const EXTERNAL_BROWSER: &str = "/usr/bin/false";

/// The flags `build` can emit (closed list).
#[derive(Debug, Clone, Copy)]
enum Flag {
    Protocol,
    User,
    AuthGroup,
    PasswdOnStdin,
    PrintCookie,
    CookieOnStdin,
    NonInter,
    ServerCert,
    NoSystemTrust,
    ReconnectTimeout,
    Resolve,
    ExternalBrowser,
    Script,
}

impl Flag {
    const fn name(self) -> &'static str {
        match self {
            Self::Protocol => "--protocol",
            Self::User => "--user",
            Self::AuthGroup => "--authgroup",
            Self::PasswdOnStdin => "--passwd-on-stdin",
            Self::PrintCookie => "--printcookie",
            Self::CookieOnStdin => "--cookie-on-stdin",
            Self::NonInter => "--non-inter",
            Self::ServerCert => "--servercert",
            Self::NoSystemTrust => "--no-system-trust",
            Self::ReconnectTimeout => "--reconnect-timeout",
            Self::Resolve => "--resolve",
            Self::ExternalBrowser => "--external-browser",
            Self::Script => "--script",
        }
    }
}

/// One token: `<flag>=<value>`.
fn valued(flag: Flag, value: &str) -> OsString {
    let mut t = OsString::from(flag.name());
    t.push("=");
    t.push(value);
    t
}

fn bare(flag: Flag) -> OsString {
    OsString::from(flag.name())
}

/// openconnect's argv (without the program name) for `profile`, reading its secret per `auth`.
/// See the module docs for the closed token list and its order.
#[must_use]
pub fn build(profile: &ProfileFields, auth: AuthInput) -> Vec<OsString> {
    build_with_resolve(profile, auth, None)
}

/// [`build`] plus `--resolve=<host>:<resolve>` before `--script=` when `resolve` is given and
/// the server host is a DNS name (task 032); otherwise exactly [`build`]'s argv. The token goes
/// before `--external-browser=`.
#[must_use]
pub fn build_with_resolve(
    profile: &ProfileFields,
    auth: AuthInput,
    resolve: Option<IpAddr>,
) -> Vec<OsString> {
    let mut argv = vec![
        valued(Flag::Protocol, profile.protocol().as_str()),
        valued(Flag::User, profile.username().as_str()),
    ];
    if let Some(g) = profile.auth_group() {
        argv.push(valued(Flag::AuthGroup, g.as_str()));
    }
    match auth {
        AuthInput::Password => {
            argv.push(bare(Flag::PasswdOnStdin));
            argv.push(bare(Flag::PrintCookie));
        }
        AuthInput::Cookie => {
            argv.push(bare(Flag::CookieOnStdin));
            argv.push(bare(Flag::NonInter));
        }
        AuthInput::None => argv.push(bare(Flag::NonInter)),
    }
    match (auth, profile.server_fingerprint()) {
        (AuthInput::None, _) => argv.push(valued(Flag::ServerCert, PROBE_PIN)),
        (AuthInput::Password | AuthInput::Cookie, Some(pin)) => {
            argv.push(valued(Flag::ServerCert, pin.as_str()));
        }
        (AuthInput::Password | AuthInput::Cookie, None) => {}
    }
    argv.push(bare(Flag::NoSystemTrust));
    if let Some(t) = profile.options().reconnect_timeout_secs {
        argv.push(valued(Flag::ReconnectTimeout, &t.secs().to_string()));
    }
    if let (Some(ip), (ArmHost::Name(host), _)) = (resolve, profile.server_url().endpoint()) {
        argv.push(valued(Flag::Resolve, &format!("{host}:{ip}")));
    }
    argv.push(valued(Flag::ExternalBrowser, EXTERNAL_BROWSER));
    argv.push(valued(Flag::Script, VPNC_WRAPPER));
    argv.push(OsString::from("--"));
    argv.push(OsString::from(profile.server_url().as_str()));
    argv
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profile::{Field, FieldError, ProfileInput, Protocol, Reason, ServerUrl, Username};

    /// A real-shaped pin (base64 of SHA-256 of the empty input).
    const PIN: &str = "pin-sha256:47DEQpj8HBSa+/TImW+5JCeuQeRkm5NMpJWZG3hSuFU=";
    /// The probe's pin, written here and not imported from `args.rs`.
    const DUMMY: &str = "pin-sha256:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=";
    /// The wrapper path, written here and not imported from `paths.rs` (task 025).
    const SCRIPT: &str =
        "/Library/PrivilegedHelperTools/dev.ofsazib.openconnect-ui/openconnect/etc/vpnc-wrapper";
    /// The external browser token (task 031), written here and not imported from `args.rs`.
    const BROWSER: &str = "--external-browser=/usr/bin/false";

    /// The allow-list, written here and not imported from `args.rs`.
    const VALUED: [&str; 7] = [
        "--protocol=",
        "--user=",
        "--authgroup=",
        "--servercert=",
        "--reconnect-timeout=",
        "--external-browser=",
        "--script=",
    ];
    const BARE: [&str; 5] = [
        "--passwd-on-stdin",
        "--printcookie",
        "--cookie-on-stdin",
        "--non-inter",
        "--no-system-trust",
    ];
    /// The trust flag (task 031.02), written here and not imported from `args.rs`.
    const NO_TRUST: &str = "--no-system-trust";

    fn fields(
        protocol: Protocol,
        username: &str,
        group: Option<&str>,
        pin: Option<&str>,
        timeout: Option<i64>,
        url: &str,
    ) -> ProfileFields {
        ProfileFields::parse(&ProfileInput {
            name: "n".into(),
            server_url: url.into(),
            protocol: Some(protocol.as_str().into()),
            username: username.into(),
            auth_group: group.map(Into::into),
            reconnect_timeout_secs: timeout,
            server_fingerprint: pin.map(Into::into),
            auth: None,
            routing: crate::profile::RoutingInput::default(),
            dns: crate::profile::DnsInput::default(),
            allow_lan: false,
            kill_switch: false,
        })
        .unwrap()
    }

    /// The same fields with `only` routing (an include and an extra network).
    fn with_routing(f: &ProfileFields) -> ProfileFields {
        let mut input = f.to_input();
        input.routing = crate::profile::RoutingInput {
            mode: Some("only".into()),
            include: vec!["10.0.0.0/8".into()],
            extra: vec!["2001:db8::/32".into()],
        };
        ProfileFields::parse(&input).unwrap()
    }

    /// T32 (task 026, G4): `build` reads no DNS value: the argv of two Profiles that differ only
    /// in `dns` is the same for every `AuthInput`, and no DNS text appears in it.
    #[test]
    fn dns_never_reaches_argv() {
        let plain = fields(
            Protocol::Anyconnect,
            "alice",
            None,
            Some(PIN),
            None,
            "vpn.example.com",
        );
        let mut input = plain.to_input();
        input.dns = crate::profile::DnsInput {
            mode: Some("custom".into()),
            servers: vec!["9.9.9.9".into(), "2620:fe::fe".into()],
            search_domains: vec!["corp.example".into()],
        };
        let custom = ProfileFields::parse(&input).unwrap();
        for auth in AuthInput::ALL {
            let a = strings(&build(&plain, auth));
            let b = strings(&build(&custom, auth));
            assert_eq!(a, b, "{auth:?}");
            for t in &b {
                for v in ["9.9.9.9", "2620", "corp.example"] {
                    assert!(!t.contains(v), "{t}");
                }
            }
        }
    }

    fn strings(argv: &[OsString]) -> Vec<String> {
        argv.iter()
            .map(|t| t.to_str().unwrap().to_owned())
            .collect()
    }

    fn assert_closed_list(argv: &[String], url: &str) {
        let n = argv.len();
        assert_eq!(argv[n - 2], "--");
        assert_eq!(argv[n - 1], url);
        assert_eq!(argv.iter().filter(|t| *t == "--").count(), 1);
        for t in &argv[..n - 2] {
            assert!(
                BARE.contains(&t.as_str()) || VALUED.iter().any(|p| t.starts_with(p)),
                "token outside the closed list: {t}"
            );
        }
    }

    #[test]
    fn every_field_combination_matches_the_token_list() {
        let url = "https://vpn.example.com";
        let mut cases = 0;
        for protocol in Protocol::ALL {
            for group in [None, Some("Group A")] {
                for pin in [None, Some(PIN)] {
                    for timeout in [None, Some(60)] {
                        for (auth, routed) in AuthInput::ALL
                            .into_iter()
                            .flat_map(|a| [(a, false), (a, true)])
                        {
                            let f = fields(protocol, "alice", group, pin, timeout, url);
                            let f = if routed { with_routing(&f) } else { f };
                            let got = strings(&build(&f, auth));
                            let mut want = vec![
                                format!("--protocol={}", protocol.as_str()),
                                "--user=alice".to_owned(),
                            ];
                            if let Some(g) = group {
                                want.push(format!("--authgroup={g}"));
                            }
                            match auth {
                                AuthInput::Password => {
                                    want.push("--passwd-on-stdin".to_owned());
                                    want.push("--printcookie".to_owned());
                                }
                                AuthInput::Cookie => {
                                    want.push("--cookie-on-stdin".to_owned());
                                    want.push("--non-inter".to_owned());
                                }
                                AuthInput::None => want.push("--non-inter".to_owned()),
                            }
                            if auth == AuthInput::None {
                                want.push(format!("--servercert={DUMMY}"));
                            } else if let Some(p) = pin {
                                want.push(format!("--servercert={p}"));
                            }
                            want.push(NO_TRUST.to_owned());
                            if let Some(t) = timeout {
                                want.push(format!("--reconnect-timeout={t}"));
                            }
                            want.push(BROWSER.to_owned());
                            want.push(format!("--script={SCRIPT}"));
                            want.push("--".to_owned());
                            want.push(url.to_owned());
                            assert_eq!(got, want);
                            assert_closed_list(&got, url);
                            // T07 (task 018, D17): `--non-inter` exactly once in a cookie run and
                            // in 013's probe (`AuthInput::None`); never in a password run.
                            let n = got.iter().filter(|t| *t == "--non-inter").count();
                            assert_eq!(n, usize::from(auth != AuthInput::Password), "{auth:?}");
                            // T12 (task 025, Guard 3): one `--script=`, the wrapper; no token
                            // names the vpnc-script or carries a route.
                            let scripts: Vec<_> =
                                got.iter().filter(|t| t.starts_with("--script=")).collect();
                            assert_eq!(scripts, [&format!("--script={SCRIPT}")]);
                            assert!(got.iter().all(|t| !t.contains("vpnc-script")));
                            assert!(got.iter().all(|t| !t.contains("10.0.0.0")));
                            cases += 1;
                        }
                    }
                }
            }
        }
        assert_eq!(cases, 336);
    }

    /// T01: `--printcookie` only with the password, never with the cookie.
    #[test]
    fn printcookie_only_for_password() {
        let f = fields(Protocol::Anyconnect, "u", None, None, None, "h");
        let pw = strings(&build(&f, AuthInput::Password));
        let i = pw.iter().position(|t| t == "--passwd-on-stdin").unwrap();
        assert_eq!(pw[i + 1], "--printcookie");
        assert_ne!(pw[i + 2], "--non-inter");
        assert!(!pw.contains(&"--non-inter".to_owned()));
        assert_eq!(pw.iter().filter(|t| *t == "--printcookie").count(), 1);
        assert!(!pw.contains(&"--cookie-on-stdin".to_owned()));
        let ck = strings(&build(&f, AuthInput::Cookie));
        assert!(ck.contains(&"--cookie-on-stdin".to_owned()));
        assert!(!ck.contains(&"--printcookie".to_owned()));
        assert!(!ck.contains(&"--passwd-on-stdin".to_owned()));
    }

    #[test]
    fn each_protocol_maps_to_its_value() {
        for (p, v) in [
            (Protocol::Anyconnect, "anyconnect"),
            (Protocol::Gp, "gp"),
            (Protocol::Pulse, "pulse"),
            (Protocol::Nc, "nc"),
            (Protocol::F5, "f5"),
            (Protocol::Fortinet, "fortinet"),
            (Protocol::Array, "array"),
        ] {
            let f = fields(p, "u", None, None, None, "h");
            assert_eq!(
                build(&f, AuthInput::Password)[0],
                *format!("--protocol={v}")
            );
        }
    }

    #[test]
    fn planted_password_never_in_argv() {
        let planted = secrecy::SecretString::from("PLANTED-pw-7d1e");
        let secret = secrecy::ExposeSecret::expose_secret(&planted).to_owned();
        for auth in AuthInput::ALL {
            for group in [None, Some("g")] {
                for pin in [None, Some(PIN)] {
                    for timeout in [None, Some(30)] {
                        let f = fields(Protocol::Anyconnect, "u", group, pin, timeout, "h");
                        let argv = strings(&build(&f, auth));
                        assert!(argv.iter().all(|t| !t.contains(&secret)));
                        let stdin_flags: Vec<&String> = argv
                            .iter()
                            .filter(|t| *t == "--passwd-on-stdin" || *t == "--cookie-on-stdin")
                            .collect();
                        let want: &[&str] = match auth {
                            AuthInput::Password => &["--passwd-on-stdin"],
                            AuthInput::Cookie => &["--cookie-on-stdin"],
                            AuthInput::None => &[],
                        };
                        assert_eq!(stdin_flags, want);
                    }
                }
            }
        }
    }

    #[test]
    fn reconnect_timeout_flag() {
        for secs in [10, 60, 3600] {
            let f = fields(Protocol::Anyconnect, "u", None, None, Some(secs), "h");
            let argv = strings(&build(&f, AuthInput::Password));
            let i = argv
                .iter()
                .position(|t| t == &format!("--reconnect-timeout={secs}"))
                .unwrap();
            assert_eq!(argv[i + 1], BROWSER);
            assert!(argv[i + 2].starts_with("--script="));
        }
        let f = fields(Protocol::Anyconnect, "u", None, None, None, "h");
        let argv = strings(&build(&f, AuthInput::Password));
        assert!(argv.iter().all(|t| !t.starts_with("--reconnect-timeout")));
    }

    #[test]
    fn script_is_pinned_and_url_is_normalized() {
        let f = fields(
            Protocol::Anyconnect,
            "u",
            None,
            None,
            None,
            "HTTPS://VPN.Example.com:8443/a/b",
        );
        let argv = strings(&build(&f, AuthInput::Cookie));
        assert!(argv.contains(&format!("--script={VPNC_WRAPPER}")));
        assert_eq!(VPNC_WRAPPER, SCRIPT);
        assert_eq!(argv.last().unwrap(), "https://vpn.example.com:8443/a/b");
        assert_closed_list(&argv, "https://vpn.example.com:8443/a/b");
    }

    #[test]
    fn hostile_values_stay_one_token() {
        // (a) refused at 001; an unvalidated value given straight to the token builder stays inside `--user=`.
        assert_eq!(
            Username::try_from("--script=/tmp/x"),
            Err(FieldError::new(Field::Username, Reason::LeadingDash))
        );
        assert_eq!(
            valued(Flag::User, "--script=/tmp/x"),
            *"--user=--script=/tmp/x"
        );
        // (b) a URL that looks like a flag is refused at 001.
        assert_eq!(
            ServerUrl::try_from("-s /tmp/x"),
            Err(FieldError::new(Field::ServerUrl, Reason::Whitespace))
        );
        assert_eq!(
            ServerUrl::try_from("-s"),
            Err(FieldError::new(Field::ServerUrl, Reason::LeadingDash))
        );
        // (c), (d) values 001 accepts that hold a space or a flag-like tail: one token each.
        let f = fields(
            Protocol::Anyconnect,
            "a --script=/tmp/x",
            Some("Group A --setuid=0"),
            None,
            None,
            "h",
        );
        let argv = strings(&build(&f, AuthInput::Password));
        assert_eq!(argv[1], "--user=a --script=/tmp/x");
        assert_eq!(argv[2], "--authgroup=Group A --setuid=0");
        assert!(
            !argv
                .iter()
                .any(|t| t == "--script=/tmp/x" || t == "--setuid=0")
        );
        assert_eq!(
            argv.iter().filter(|t| t.starts_with("--script=")).count(),
            1
        );
        assert_closed_list(&argv, "https://h");
        // (e) every AuthInput with a secret yields exactly one stdin flag.
        for auth in [AuthInput::Password, AuthInput::Cookie] {
            let argv = strings(&build(&f, auth));
            assert_eq!(
                argv.iter()
                    .filter(|t| *t == "--passwd-on-stdin" || *t == "--cookie-on-stdin")
                    .count(),
                1
            );
        }
    }

    /// Task 013 T02/T03: the probe's argv has no secret flag, `--printcookie` or Profile pin, and
    /// exactly one `--servercert=`, the never-matching one.
    #[test]
    fn probe_argv_has_no_stdin_flag_and_the_dummy_pin() {
        for pin in [None, Some(PIN)] {
            let f = fields(Protocol::Anyconnect, "u", Some("g"), pin, Some(30), "h");
            let argv = strings(&build(&f, AuthInput::None));
            for flag in ["--passwd-on-stdin", "--cookie-on-stdin", "--printcookie"] {
                assert!(!argv.contains(&flag.to_owned()), "{flag}");
            }
            let certs: Vec<&String> = argv
                .iter()
                .filter(|t| t.starts_with("--servercert"))
                .collect();
            assert_eq!(certs, [&format!("--servercert={DUMMY}")]);
            assert!(argv.iter().all(|t| !t.contains(PIN)));
            assert_closed_list(&argv, "https://h");
        }
    }

    #[test]
    fn probe_pin_shape() {
        assert_eq!(PROBE_PIN, DUMMY);
        let body = PROBE_PIN.strip_prefix("pin-sha256:").unwrap();
        assert_eq!(body.len(), 44);
        assert!(body[..43].bytes().all(|b| b == b'A'));
        assert!(body.ends_with('='));
        assert_eq!(
            crate::profile::Fingerprint::try_from(PROBE_PIN)
                .unwrap()
                .as_str(),
            PROBE_PIN
        );
        assert_eq!(
            crate::openconnect::OutputMode::of(AuthInput::None),
            crate::openconnect::OutputMode::Plain
        );
    }

    /// T8 (task 031, human ruling on openconnect's `hpke.c` external-browser spawn): every argv,
    /// for every `AuthInput`, with and without `--resolve`, holds exactly one
    /// `--external-browser=/usr/bin/false`, directly before `--script=`.
    #[test]
    fn external_browser_pinned_for_every_auth_input() {
        assert_eq!(EXTERNAL_BROWSER, "/usr/bin/false");
        let v4: IpAddr = "203.0.113.7".parse().unwrap();
        for auth in AuthInput::ALL {
            for pin in [None, Some(PIN)] {
                let f = fields(
                    Protocol::Gp,
                    "u",
                    Some("g"),
                    pin,
                    Some(30),
                    "vpn.example.com",
                );
                for argv in [
                    build(&f, auth),
                    build_with_resolve(&f, auth, Some(v4)),
                    build_with_resolve(&f, auth, None),
                ] {
                    let argv = strings(&argv);
                    let browsers: Vec<_> = argv
                        .iter()
                        .enumerate()
                        .filter(|(_, t)| t.starts_with("--external-browser"))
                        .collect();
                    assert_eq!(browsers.len(), 1, "{auth:?}");
                    let (i, t) = browsers[0];
                    assert_eq!(t, BROWSER, "{auth:?}");
                    assert!(argv[i + 1].starts_with("--script="), "{auth:?}");
                    if !argv.iter().any(|t| t.starts_with("--resolve=")) {
                        assert_closed_list(&argv, "https://vpn.example.com");
                    }
                }
            }
        }
    }

    /// T31 (task 032): `--resolve` only for a DNS-name host with an address.
    #[test]
    fn resolve_flag_rows() {
        let fields = |url: &str| {
            ProfileFields::parse(&ProfileInput {
                name: "Work".into(),
                server_url: url.into(),
                username: "u".into(),
                ..ProfileInput::default()
            })
            .unwrap()
        };
        let dns = fields("vpn.example.com:8443");
        let v4: IpAddr = "203.0.113.7".parse().unwrap();
        let v6: IpAddr = "2001:db8::7".parse().unwrap();
        let with = build_with_resolve(&dns, AuthInput::Password, Some(v4));
        let script = with
            .iter()
            .position(|t| t.to_str().unwrap().starts_with("--script="))
            .unwrap();
        assert_eq!(with[script - 1], BROWSER);
        assert_eq!(with[script - 2], "--resolve=vpn.example.com:203.0.113.7");
        assert_eq!(with.len(), build(&dns, AuthInput::Password).len() + 1);
        let with6 = build_with_resolve(&dns, AuthInput::Cookie, Some(v6));
        assert!(
            with6
                .iter()
                .any(|t| t == "--resolve=vpn.example.com:2001:db8::7")
        );
        for ip_host in ["203.0.113.9", "[2001:db8::9]"] {
            let f = fields(ip_host);
            assert_eq!(
                build_with_resolve(&f, AuthInput::Password, Some(v4)),
                build(&f, AuthInput::Password),
                "{ip_host}"
            );
        }
        assert_eq!(
            build_with_resolve(&dns, AuthInput::Password, None),
            build(&dns, AuthInput::Password)
        );
    }

    /// T1 (task 031.02, AC1, G1): every argv, for every `AuthInput`, with and without a pin and
    /// with and without `--resolve`, holds exactly one `--no-system-trust` (directly after the
    /// `--servercert` slot) and no `--cafile`; `--servercert=` is the probe's pin for
    /// `AuthInput::None`, the Profile's pin for a password or cookie run with one, and absent
    /// for a pinless password or cookie run.
    #[test]
    fn no_system_trust_in_every_argv() {
        let v4: IpAddr = "203.0.113.7".parse().unwrap();
        let mut cases = 0;
        for auth in AuthInput::ALL {
            for pin in [None, Some(PIN)] {
                let f = fields(
                    Protocol::Anyconnect,
                    "u",
                    Some("g"),
                    pin,
                    Some(30),
                    "vpn.example.com",
                );
                for argv in [build(&f, auth), build_with_resolve(&f, auth, Some(v4))] {
                    let argv = strings(&argv);
                    assert_eq!(
                        argv.iter().filter(|t| *t == NO_TRUST).count(),
                        1,
                        "{auth:?}"
                    );
                    assert!(argv.iter().all(|t| !t.starts_with("--cafile")), "{auth:?}");
                    let certs: Vec<&String> = argv
                        .iter()
                        .filter(|t| t.starts_with("--servercert"))
                        .collect();
                    let want: Vec<String> = match (auth, pin) {
                        (AuthInput::None, _) => vec![format!("--servercert={DUMMY}")],
                        (_, Some(p)) => vec![format!("--servercert={p}")],
                        (_, None) => vec![],
                    };
                    assert_eq!(certs, want.iter().collect::<Vec<_>>(), "{auth:?} {pin:?}");
                    let at = argv.iter().position(|t| t == NO_TRUST).unwrap();
                    if let Some(c) = argv.iter().position(|t| t.starts_with("--servercert=")) {
                        assert_eq!(at, c + 1, "{auth:?}");
                    }
                    assert_eq!(argv[at + 1], "--reconnect-timeout=30", "{auth:?}");
                    cases += 1;
                }
            }
        }
        assert_eq!(cases, 12);
    }

    /// T1 (G1 default): a token the closed list does not hold, defined here, is refused by the
    /// closed-list check, `--cafile` included.
    #[test]
    #[should_panic(expected = "token outside the closed list: --cafile=/tmp/ocui-t1")]
    fn closed_list_refuses_a_cafile_token() {
        let f = fields(Protocol::Anyconnect, "u", None, Some(PIN), None, "h");
        let mut argv = strings(&build(&f, AuthInput::Password));
        argv.insert(0, "--cafile=/tmp/ocui-t1".to_owned());
        assert_closed_list(&argv, "https://h");
    }
}
