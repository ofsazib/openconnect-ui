//! The host facts the scenarios assert, each read from a tool's output with a fixed argv: the
//! utun interfaces (`ifconfig -l`), a route's gateway and interface (`route -n get <dest>`), and
//! the container's own pin (`docker exec`). Also the two actions on the outside world:
//! `docker restart` and the kill step.

use std::collections::BTreeSet;
use std::path::Path;

use ocui_core::openconnect::paths::OPENCONNECT;
use ocui_core::profile::{Fingerprint, PIN_PREFIX};
use tokio::process::Command;

/// Why a host step failed: a message naming the tool and its status, never a secret.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostError(pub String);

/// A route as `route -n get` prints it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Route {
    /// The `gateway:` field, when there is one.
    pub gateway: Option<String>,
    /// The `interface:` field.
    pub interface: String,
}

/// Parses `route -n get <dest>` output: the `gateway:` (optional) and `interface:` (required)
/// fields.
///
/// # Errors
/// [`HostError`] when there is no `interface:` line.
pub fn parse_route(text: &str) -> Result<Route, HostError> {
    let field = |name: &str| {
        text.lines()
            .filter_map(|l| l.trim().strip_prefix(name))
            .map(|v| v.trim().to_owned())
            .next()
    };
    let interface =
        field("interface:").ok_or_else(|| HostError("route: no interface: line".into()))?;
    Ok(Route {
        gateway: field("gateway:"),
        interface,
    })
}

/// The `utun*` names in `ifconfig -l` output.
#[must_use]
pub fn parse_utuns(text: &str) -> BTreeSet<String> {
    text.split_whitespace()
        .filter(|n| n.starts_with("utun"))
        .map(str::to_owned)
        .collect()
}

async fn output(program: &str, args: &[&str]) -> Result<String, HostError> {
    let out = Command::new(program)
        .args(args)
        .output()
        .await
        .map_err(|e| HostError(format!("{program}: {}", e.kind())))?;
    if !out.status.success() {
        return Err(HostError(format!(
            "{program} {}: {}",
            args.first().unwrap_or(&""),
            out.status
        )));
    }
    String::from_utf8(out.stdout).map_err(|_| HostError(format!("{program}: output is not UTF-8")))
}

/// The current utun interfaces.
///
/// # Errors
/// [`HostError`] when `ifconfig -l` fails.
pub async fn utun_interfaces() -> Result<BTreeSet<String>, HostError> {
    Ok(parse_utuns(&output("ifconfig", &["-l"]).await?))
}

/// The route to `dest` (`route -n get <dest>`).
///
/// # Errors
/// [`HostError`] when `route` fails or prints no interface.
pub async fn route(dest: &str) -> Result<Route, HostError> {
    parse_route(&output("route", &["-n", "get", dest]).await?)
}

/// The default route; it must have a gateway.
///
/// # Errors
/// [`HostError`] when there is none.
pub async fn default_route() -> Result<Route, HostError> {
    let r = route("default").await?;
    if r.gateway.is_none() {
        return Err(HostError("route -n get default: no gateway: line".into()));
    }
    Ok(r)
}

/// `docker restart <container>` (ocserv drops every session).
///
/// # Errors
/// [`HostError`] when docker fails.
pub async fn docker_restart(container: &str) -> Result<(), HostError> {
    output("docker", &["restart", container]).await.map(|_| ())
}

const PIN_PIPELINE: &str = "openssl x509 -in /etc/ocserv/server-cert.pem -pubkey -noout \
    | openssl pkey -pubin -outform der | openssl dgst -sha256 -binary | openssl base64 -A";

/// The container certificate's pin, computed inside the container from its certificate (an
/// oracle independent of openconnect), parsed by `Fingerprint`'s own rule.
///
/// # Errors
/// [`HostError`] when docker fails or the result is not a pin.
pub async fn server_pin(container: &str) -> Result<Fingerprint, HostError> {
    let b64 = output("docker", &["exec", container, "sh", "-c", PIN_PIPELINE]).await?;
    Fingerprint::try_from(format!("{PIN_PREFIX}{}", b64.trim()).as_str())
        .map_err(|_| HostError("the container's pin does not parse".into()))
}

/// Runs the kill step: `bash <kill> <pinned openconnect path>`; it must signal a process (exit 0).
///
/// # Errors
/// [`HostError`] when the script fails or matched nothing.
pub async fn kill_openconnect(kill: &Path) -> Result<(), HostError> {
    let kill = kill
        .to_str()
        .ok_or_else(|| HostError("kill path is not UTF-8".into()))?;
    output("bash", &[kill, OPENCONNECT]).await.map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    const DEFAULT: &str = "   route to: default\ndestination: default\n       mask: default\n    gateway: 192.168.1.1\n  interface: en0\n      flags: <UP,GATEWAY,DONE,STATIC,PRCLONING,GLOBAL>\n";
    const LOOPBACK: &str = "   route to: localhost\ndestination: localhost\n  interface: lo0\n      flags: <UP,HOST,DONE,LOCAL>\n";

    #[test]
    fn default_route_sample() {
        assert_eq!(
            parse_route(DEFAULT).unwrap(),
            Route {
                gateway: Some("192.168.1.1".into()),
                interface: "en0".into()
            }
        );
    }

    #[test]
    fn loopback_route_sample() {
        let r = parse_route(LOOPBACK).unwrap();
        assert_eq!(r.interface, "lo0");
        assert_eq!(r.gateway, None);
    }

    #[test]
    fn a_route_without_interface_is_an_error() {
        assert!(parse_route("   route to: default\n    gateway: 1.2.3.4\n").is_err());
        assert!(parse_route("").is_err());
    }

    #[test]
    fn utun_sample() {
        let set = parse_utuns("lo0 gif0 stf0 en0 utun0 utun1 bridge0 utun10\n");
        assert_eq!(
            set.into_iter().collect::<Vec<_>>(),
            ["utun0", "utun1", "utun10"]
        );
        assert!(parse_utuns("lo0 en0\n").is_empty());
    }
}
