//! The DNS `OCUI_*` environment variables the Helper adds to openconnect's environment (task
//! 026), read by the vpnc-wrapper (`packaging/vpnc-wrapper.sh`).
//!
//! [`DnsEnv::of`] is the only constructor, and it reads a validated [`Dns`]. Its names are a
//! closed list: `OCUI_DNS_MODE` (`server` or `custom`), then `OCUI_DNS_<i>` for each server and
//! `OCUI_SEARCH_<i>` for each search domain (`custom` mode; `server` mode has none), `i` counting
//! from 0 in list order (below [`MAX_DNS_SERVERS`] / [`MAX_SEARCH_DOMAINS`]). A server's value is
//! [`DnsServer::env_value`](crate::profile::DnsServer::env_value) (IPv4 as stored, IPv6 fully expanded); a domain's is its stored
//! ASCII text.

use crate::profile::{Dns, MAX_DNS_SERVERS, MAX_SEARCH_DOMAINS};

/// The mode variable.
pub const DNS_MODE: &str = "OCUI_DNS_MODE";
/// The prefix of a server's variable.
pub const DNS_PREFIX: &str = "OCUI_DNS_";
/// The prefix of a search domain's variable.
pub const SEARCH_PREFIX: &str = "OCUI_SEARCH_";

/// The DNS `OCUI_*` pairs of one Profile, in order (module docs).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DnsEnv(Vec<(String, String)>);

impl DnsEnv {
    /// The variables of `dns`.
    #[must_use]
    pub fn of(dns: &Dns) -> Self {
        let mut vars = vec![(DNS_MODE.to_owned(), dns.mode().as_str().to_owned())];
        for (i, s) in dns.servers().iter().enumerate().take(MAX_DNS_SERVERS) {
            vars.push((format!("{DNS_PREFIX}{i}"), s.env_value()));
        }
        for (i, d) in dns
            .search_domains()
            .iter()
            .enumerate()
            .take(MAX_SEARCH_DOMAINS)
        {
            vars.push((format!("{SEARCH_PREFIX}{i}"), d.as_str().to_owned()));
        }
        Self(vars)
    }

    /// The `(name, value)` pairs, in order.
    pub fn iter(&self) -> impl Iterator<Item = (&str, &str)> {
        self.0.iter().map(|(n, v)| (n.as_str(), v.as_str()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profile::DnsInput;

    pub(crate) fn dns(mode: &str, servers: &[&str], domains: &[&str]) -> Dns {
        Dns::parse(&DnsInput {
            mode: Some(mode.into()),
            servers: servers.iter().map(|s| (*s).to_owned()).collect(),
            search_domains: domains.iter().map(|s| (*s).to_owned()).collect(),
        })
        .unwrap()
    }

    fn pairs(env: &DnsEnv) -> Vec<(String, String)> {
        env.iter()
            .map(|(n, v)| (n.to_owned(), v.to_owned()))
            .collect()
    }

    fn p(n: &str, v: &str) -> (String, String) {
        (n.to_owned(), v.to_owned())
    }

    /// T14 (AC2, §8 4 + 8): the closed list of names and values for each DNS case.
    #[test]
    fn env_closed_list() {
        assert_eq!(
            pairs(&DnsEnv::of(&Dns::default())),
            [p("OCUI_DNS_MODE", "server")]
        );
        assert_eq!(
            pairs(&DnsEnv::of(&dns("custom", &["9.9.9.9"], &[]))),
            [p("OCUI_DNS_MODE", "custom"), p("OCUI_DNS_0", "9.9.9.9")]
        );
        assert_eq!(
            pairs(&DnsEnv::of(&dns(
                "custom",
                &["9.9.9.9", "2620:fe::fe"],
                &["corp.example", "Eng.Corp.Example"]
            ))),
            [
                p("OCUI_DNS_MODE", "custom"),
                p("OCUI_DNS_0", "9.9.9.9"),
                p("OCUI_DNS_1", "2620:00fe:0000:0000:0000:0000:0000:00fe"),
                p("OCUI_SEARCH_0", "corp.example"),
                p("OCUI_SEARCH_1", "eng.corp.example"),
            ]
        );
        let domains: Vec<String> = (0..8).map(|i| format!("d{i}.example")).collect();
        let refs: Vec<&str> = domains.iter().map(String::as_str).collect();
        let env = DnsEnv::of(&dns(
            "custom",
            &["9.9.9.9", "1.1.1.1", "8.8.8.8", "2620:fe::fe"],
            &refs,
        ));
        let names: Vec<_> = env.iter().map(|(n, _)| n.to_owned()).collect();
        assert_eq!(names.len(), 13);
        assert_eq!(names.last().unwrap(), "OCUI_SEARCH_7");
        for n in &names {
            let ok = n == DNS_MODE
                || [
                    (DNS_PREFIX, MAX_DNS_SERVERS),
                    (SEARCH_PREFIX, MAX_SEARCH_DOMAINS),
                ]
                .iter()
                .any(|(pre, max)| {
                    n.strip_prefix(pre)
                        .and_then(|i| i.parse::<usize>().ok())
                        .is_some_and(|i| i < *max)
                });
            assert!(ok, "{n}");
        }
    }
}
