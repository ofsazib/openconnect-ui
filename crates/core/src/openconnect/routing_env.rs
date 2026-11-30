//! The `OCUI_*` environment variables the Helper adds to openconnect's environment (task 025),
//! read by the vpnc-wrapper (`packaging/vpnc-wrapper.sh`).
//!
//! [`RoutingEnv::of`] is the only constructor, and it reads a validated [`Routing`]. Its names
//! are a closed list: `OCUI_ROUTING_MODE` (`server` or `only`), then `OCUI_INCLUDE_<i>` for each
//! `include` network (`only` mode; `server` mode has none) and `OCUI_EXTRA_<i>` for each `extra`
//! network, `i` counting from 0 in list order (below [`MAX_ROUTES`]). Each value is
//! [`Cidr::env_value`]: IPv4 canonical, IPv6 fully expanded.

use crate::profile::{Cidr, MAX_ROUTES, Routing};

/// The mode variable.
pub const MODE: &str = "OCUI_ROUTING_MODE";
/// The prefix of an `include` entry's variable.
pub const INCLUDE_PREFIX: &str = "OCUI_INCLUDE_";
/// The prefix of an `extra` entry's variable.
pub const EXTRA_PREFIX: &str = "OCUI_EXTRA_";

/// The `OCUI_*` pairs of one Profile's routing, in order (module docs).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoutingEnv(Vec<(String, String)>);

impl RoutingEnv {
    /// The variables of `routing`.
    #[must_use]
    pub fn of(routing: &Routing) -> Self {
        let mut vars = vec![(MODE.to_owned(), routing.mode().as_str().to_owned())];
        let mut list = |prefix: &str, nets: &[Cidr]| {
            for (i, c) in nets.iter().enumerate().take(MAX_ROUTES) {
                vars.push((format!("{prefix}{i}"), c.env_value()));
            }
        };
        list(INCLUDE_PREFIX, routing.include());
        list(EXTRA_PREFIX, routing.extra());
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
    use crate::profile::RoutingInput;

    fn routing(mode: &str, include: &[&str], extra: &[&str]) -> Routing {
        Routing::parse(&RoutingInput {
            mode: Some(mode.into()),
            include: include.iter().map(|s| (*s).to_owned()).collect(),
            extra: extra.iter().map(|s| (*s).to_owned()).collect(),
        })
        .unwrap()
    }

    fn pairs(env: &RoutingEnv) -> Vec<(String, String)> {
        env.iter()
            .map(|(n, v)| (n.to_owned(), v.to_owned()))
            .collect()
    }

    fn p(n: &str, v: &str) -> (String, String) {
        (n.to_owned(), v.to_owned())
    }

    /// T4 (AC4): the closed list of names and values for each routing case.
    #[test]
    fn env_closed_list() {
        assert_eq!(
            pairs(&RoutingEnv::of(&Routing::default())),
            [p("OCUI_ROUTING_MODE", "server")]
        );
        assert_eq!(
            pairs(&RoutingEnv::of(&routing("server", &[], &["172.16.0.0/12"]))),
            [
                p("OCUI_ROUTING_MODE", "server"),
                p("OCUI_EXTRA_0", "172.16.0.0/12")
            ]
        );
        assert_eq!(
            pairs(&RoutingEnv::of(&routing(
                "only",
                &["10.0.0.0/8", "2001:db8::/32"],
                &["192.168.1.0/24"]
            ))),
            [
                p("OCUI_ROUTING_MODE", "only"),
                p("OCUI_INCLUDE_0", "10.0.0.0/8"),
                p(
                    "OCUI_INCLUDE_1",
                    "2001:0db8:0000:0000:0000:0000:0000:0000/32"
                ),
                p("OCUI_EXTRA_0", "192.168.1.0/24"),
            ]
        );
        let many: Vec<String> = (0..64).map(|i| format!("10.{i}.0.0/16")).collect();
        let refs: Vec<&str> = many.iter().map(String::as_str).collect();
        let env = RoutingEnv::of(&routing("only", &refs, &refs[..0]));
        let names: Vec<_> = env.iter().map(|(n, _)| n.to_owned()).collect();
        assert_eq!(names.len(), 65);
        assert_eq!(names.last().unwrap(), "OCUI_INCLUDE_63");
        for n in &names {
            let ok = n == MODE
                || [INCLUDE_PREFIX, EXTRA_PREFIX].iter().any(|pre| {
                    n.strip_prefix(pre)
                        .and_then(|i| i.parse::<usize>().ok())
                        .is_some_and(|i| i < MAX_ROUTES)
                });
            assert!(ok, "{n}");
        }
    }
}
