//! Every `OCUI_*` variable the Helper adds to openconnect's environment for one Profile: the
//! [`RoutingEnv`] pairs (task 025), then the [`DnsEnv`] pairs (task 026).
//!
//! [`ProfileEnv::of`] is the only constructor, and it reads validated [`ProfileFields`]; the
//! Helper's `apply_tunnel_env` takes only this type.

use super::dns_env::DnsEnv;
use super::routing_env::RoutingEnv;
use crate::profile::ProfileFields;

/// The `OCUI_*` pairs of one Profile, in order: routing, then DNS.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProfileEnv(Vec<(String, String)>);

impl ProfileEnv {
    /// The variables of `fields`' routing and DNS.
    #[must_use]
    pub fn of(fields: &ProfileFields) -> Self {
        let routing = RoutingEnv::of(fields.routing());
        let dns = DnsEnv::of(fields.dns());
        Self(
            routing
                .iter()
                .chain(dns.iter())
                .map(|(n, v)| (n.to_owned(), v.to_owned()))
                .collect(),
        )
    }

    /// The `(name, value)` pairs, in order.
    pub fn iter(&self) -> impl Iterator<Item = (&str, &str)> {
        self.0.iter().map(|(n, v)| (n.as_str(), v.as_str()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profile::{DnsInput, ProfileInput, RoutingInput};

    /// T14 (task 026): routing pairs first, then DNS pairs, nothing else.
    #[test]
    fn routing_then_dns() {
        let fields = ProfileFields::parse(&ProfileInput {
            name: "W".into(),
            server_url: "vpn.example.com".into(),
            username: "u".into(),
            routing: RoutingInput {
                mode: Some("server".into()),
                include: Vec::new(),
                extra: vec!["172.16.0.0/12".into()],
            },
            dns: DnsInput {
                mode: Some("custom".into()),
                servers: vec!["9.9.9.9".into()],
                search_domains: vec!["corp.example".into()],
            },
            ..ProfileInput::default()
        })
        .unwrap();
        let env = ProfileEnv::of(&fields);
        let got: Vec<(&str, &str)> = env.iter().collect();
        assert_eq!(
            got,
            [
                ("OCUI_ROUTING_MODE", "server"),
                ("OCUI_EXTRA_0", "172.16.0.0/12"),
                ("OCUI_DNS_MODE", "custom"),
                ("OCUI_DNS_0", "9.9.9.9"),
                ("OCUI_SEARCH_0", "corp.example"),
            ]
        );
    }
}
