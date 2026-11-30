//! What `scripts/it.sh` hands the scenarios, through four environment variables (closed list):
//! `OCUI_IT_PORT` (1..=65535, the container's TCP port on 127.0.0.1), `OCUI_IT_CONTAINER` (the
//! container id, 12–64 of `0-9a-f`), `OCUI_IT_KILL` (the absolute path of an existing file:
//! `tests/it/kill-openconnect.sh`) and `OCUI_IT_RUN_PROFILES` (an absolute path: the file each
//! scenario appends its Profile id to). Each is required; a refusal names the variable only.

use std::path::{Path, PathBuf};

/// The run's parameters.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ItEnv {
    /// The container's port on 127.0.0.1.
    pub port: u16,
    /// The container id.
    pub container: String,
    /// The kill step script.
    pub kill: PathBuf,
    /// The run-profiles file.
    pub run_profiles: PathBuf,
}

/// Why the environment was refused (the variable's name).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EnvError {
    /// Not set (or not UTF-8).
    Missing(&'static str),
    /// Set but outside its rule.
    Invalid(&'static str),
}

/// Reads the four variables through `get`.
///
/// # Errors
/// [`EnvError`] naming the first variable that is missing or invalid.
pub fn from_lookup(get: impl Fn(&str) -> Option<String>) -> Result<ItEnv, EnvError> {
    let need = |name: &'static str| get(name).ok_or(EnvError::Missing(name));
    let port = need("OCUI_IT_PORT")?
        .parse::<u16>()
        .ok()
        .filter(|p| *p != 0)
        .ok_or(EnvError::Invalid("OCUI_IT_PORT"))?;
    let container = need("OCUI_IT_CONTAINER")?;
    let ok = (12..=64).contains(&container.len())
        && container
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
    if !ok {
        return Err(EnvError::Invalid("OCUI_IT_CONTAINER"));
    }
    let kill = PathBuf::from(need("OCUI_IT_KILL")?);
    if !kill.is_absolute() || !kill.is_file() {
        return Err(EnvError::Invalid("OCUI_IT_KILL"));
    }
    let run_profiles = PathBuf::from(need("OCUI_IT_RUN_PROFILES")?);
    if !Path::new(&run_profiles).is_absolute() {
        return Err(EnvError::Invalid("OCUI_IT_RUN_PROFILES"));
    }
    Ok(ItEnv {
        port,
        container,
        kill,
        run_profiles,
    })
}

/// [`from_lookup`] over the process environment.
///
/// # Errors
/// As [`from_lookup`].
pub fn from_env() -> Result<ItEnv, EnvError> {
    from_lookup(|name| std::env::var(name).ok())
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;

    fn good() -> HashMap<&'static str, String> {
        HashMap::from([
            ("OCUI_IT_PORT", "34567".to_owned()),
            ("OCUI_IT_CONTAINER", "f64ec69d8e1b".to_owned()),
            (
                "OCUI_IT_KILL",
                concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml").to_owned(),
            ),
            (
                "OCUI_IT_RUN_PROFILES",
                "/tmp/ocui-it.x/run-profiles".to_owned(),
            ),
        ])
    }

    fn read(vars: &HashMap<&'static str, String>) -> Result<ItEnv, EnvError> {
        from_lookup(|n| vars.get(n).cloned())
    }

    #[test]
    fn the_four_variables_pass() {
        let env = read(&good()).unwrap();
        assert_eq!(env.port, 34567);
        assert_eq!(env.container, "f64ec69d8e1b");
    }

    #[test]
    fn each_missing_variable_is_named() {
        for name in [
            "OCUI_IT_PORT",
            "OCUI_IT_CONTAINER",
            "OCUI_IT_KILL",
            "OCUI_IT_RUN_PROFILES",
        ] {
            let mut vars = good();
            vars.remove(name);
            assert_eq!(read(&vars), Err(EnvError::Missing(name)));
        }
    }

    #[test]
    fn invalid_values_are_refused() {
        let cases = [
            ("OCUI_IT_PORT", "0"),
            ("OCUI_IT_PORT", "65536"),
            ("OCUI_IT_PORT", "x"),
            ("OCUI_IT_PORT", ""),
            ("OCUI_IT_CONTAINER", "ABCDEF123456"),
            ("OCUI_IT_CONTAINER", "f64ec69d8e1"),
            ("OCUI_IT_CONTAINER", &"a".repeat(65)),
            ("OCUI_IT_KILL", "tests/it/kill-openconnect.sh"),
            ("OCUI_IT_KILL", "/nonexistent/kill-openconnect.sh"),
            ("OCUI_IT_RUN_PROFILES", "run-profiles"),
        ];
        for (name, value) in cases {
            let mut vars = good();
            vars.insert(name, value.to_owned());
            assert_eq!(read(&vars), Err(EnvError::Invalid(name)), "{name}={value}");
        }
    }

    #[test]
    fn the_bounds_pass() {
        for (name, value) in [
            ("OCUI_IT_PORT", "1".to_owned()),
            ("OCUI_IT_PORT", "65535".to_owned()),
            ("OCUI_IT_CONTAINER", "a".repeat(64)),
        ] {
            let mut vars = good();
            vars.insert(name, value.clone());
            assert!(read(&vars).is_ok(), "{name}={value}");
        }
    }
}
