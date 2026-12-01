//! The host facts the scenarios assert, each read from a tool's output with a fixed argv: the
//! utun interfaces (`ifconfig -l`), a route's gateway and interface (`route -n get <dest>`), and
//! the container's own pin and certificate (`docker exec`). Also the actions on the outside
//! world: `docker restart`, the kill step and (task 031.02) [`BrewGnutls`], which changes
//! Homebrew's `etc/gnutls` for one scenario and restores it on drop.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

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

/// The most bytes [`server_cert`] accepts.
const MAX_CERT: usize = 16 * 1024;

/// The container's certificate (`/etc/ocserv/server-cert.pem`, PEM): exactly one
/// `CERTIFICATE` block, at most 16 KiB (task 031.02: planted as a CA on the host).
///
/// # Errors
/// [`HostError`] when docker fails or the output is not one certificate.
pub async fn server_cert(container: &str) -> Result<String, HostError> {
    let pem = output(
        "docker",
        &["exec", container, "cat", "/etc/ocserv/server-cert.pem"],
    )
    .await?;
    let begins = pem.matches("-----BEGIN CERTIFICATE-----").count();
    let ends = pem.matches("-----END CERTIFICATE-----").count();
    if pem.len() > MAX_CERT || begins != 1 || ends != 1 || pem.matches("-----BEGIN").count() != 1 {
        return Err(HostError(
            "the container's certificate is not one PEM certificate".into(),
        ));
    }
    Ok(pem)
}

/// Homebrew's `etc/gnutls` on this Mac (task 031.02): `<brew>` is the first of `/opt/homebrew`,
/// `/usr/local` holding `bin/openconnect` (as the bundle step picks it). Each change moves the
/// original aside as `<path>.ocui-it-<pid>`; drop removes what the scenario wrote and moves the
/// originals back, in reverse order. A SIGKILL of the run leaves the `.ocui-it-<pid>` entries:
/// move them back by hand.
pub struct BrewGnutls {
    dir: PathBuf,
    moved: Vec<(PathBuf, Option<PathBuf>)>,
}

impl BrewGnutls {
    /// Finds `<brew>/etc/gnutls`.
    ///
    /// # Errors
    /// [`HostError`] when no Homebrew openconnect is installed or the directory is missing.
    pub fn find() -> Result<Self, HostError> {
        let brew = ["/opt/homebrew", "/usr/local"]
            .into_iter()
            .map(PathBuf::from)
            .find(|b| b.join("bin/openconnect").exists())
            .ok_or_else(|| HostError("no Homebrew openconnect".into()))?;
        let dir = brew.join("etc/gnutls");
        if !dir.is_dir() {
            return Err(HostError(format!("{} is not a directory", dir.display())));
        }
        Ok(Self {
            dir,
            moved: Vec::new(),
        })
    }

    fn aside(&mut self, at: PathBuf) -> Result<(), HostError> {
        let saved = if std::fs::symlink_metadata(&at).is_ok() {
            let to = PathBuf::from(format!("{}.ocui-it-{}", at.display(), std::process::id()));
            std::fs::rename(&at, &to)
                .map_err(|e| HostError(format!("move {} aside: {}", at.display(), e.kind())))?;
            Some(to)
        } else {
            None
        };
        self.moved.push((at, saved));
        Ok(())
    }

    /// Writes `body` as `<brew>/etc/gnutls/<name>` (`cert.pem` or `config`), the original moved
    /// aside.
    ///
    /// # Errors
    /// [`HostError`] when a file operation fails.
    pub fn plant(&mut self, name: &str, body: &[u8]) -> Result<(), HostError> {
        let at = self.dir.join(name);
        self.aside(at.clone())?;
        std::fs::write(&at, body)
            .map_err(|e| HostError(format!("write {}: {}", at.display(), e.kind())))
    }

    /// Moves the whole `<brew>/etc/gnutls` directory aside.
    ///
    /// # Errors
    /// [`HostError`] when the rename fails.
    pub fn hide(&mut self) -> Result<(), HostError> {
        self.aside(self.dir.clone())
    }
}

impl Drop for BrewGnutls {
    fn drop(&mut self) {
        while let Some((at, saved)) = self.moved.pop() {
            match std::fs::symlink_metadata(&at) {
                Ok(m) if m.is_dir() => {
                    let _ = std::fs::remove_dir_all(&at);
                }
                Ok(_) => {
                    let _ = std::fs::remove_file(&at);
                }
                Err(_) => {}
            }
            if let Some(saved) = saved {
                let _ = std::fs::rename(saved, &at);
            }
        }
    }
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
