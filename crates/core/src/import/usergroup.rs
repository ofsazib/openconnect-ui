//! The user-group rule both parsers share: openconnect's `--usergroup` (`-g`) and `AnyConnect`'s
//! `UserGroup` are the path of the first request URL (`man openconnect`: `--usergroup=loginPath
//! vpn.server.com` equals `https://vpn.server.com/loginPath`), so the group becomes the server's
//! URL path, checked by 001's [`ServerUrl`].

use crate::profile::{FieldError, ServerUrl};

/// What [`with_user_group`] did (closed list).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UserGroup {
    /// The new server text (`https://<authority>/<group>`), accepted by 001.
    Applied(String),
    /// The server already has a URL path; it is kept and the group is not added.
    ServerHasPath,
    /// The group is empty once its leading `/`s are stripped.
    Empty,
    /// The server itself is refused by 001; it is left as it is (the candidate's own check
    /// reports it).
    ServerRefused,
    /// 001 refused the server with the group as its path.
    Invalid(FieldError),
}

/// Applies `group` to `server`: leading `/`s of `group` stripped; an empty group →
/// [`UserGroup::Empty`]; a server whose stored path is empty or `/` → the group appended and
/// checked by [`ServerUrl`]; any other path → [`UserGroup::ServerHasPath`].
#[must_use]
pub fn with_user_group(server: &str, group: &str) -> UserGroup {
    let group = group.trim_start_matches('/');
    if group.is_empty() {
        return UserGroup::Empty;
    }
    let Ok(url) = ServerUrl::try_from(server) else {
        return UserGroup::ServerRefused;
    };
    let stored = url.as_str();
    let rest = stored.strip_prefix("https://").unwrap_or(stored);
    let path = rest.find('/').map_or("", |i| &rest[i..]);
    if !(path.is_empty() || path == "/") {
        return UserGroup::ServerHasPath;
    }
    let base = stored.strip_suffix('/').unwrap_or(stored);
    match ServerUrl::try_from(format!("{base}/{group}").as_str()) {
        Ok(u) => UserGroup::Applied(u.as_str().to_owned()),
        Err(e) => UserGroup::Invalid(e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profile::{Field, Reason};

    /// T37: the user-group rule.
    #[test]
    fn user_group_to_path_rule() {
        let applied = |s: &str| UserGroup::Applied(s.to_owned());
        assert_eq!(
            with_user_group("vpn.example.com", "Staff"),
            applied("https://vpn.example.com/Staff")
        );
        assert_eq!(
            with_user_group("vpn.example.com", "//Staff"),
            applied("https://vpn.example.com/Staff")
        );
        assert_eq!(
            with_user_group("https://vpn.example.com/", "Staff"),
            applied("https://vpn.example.com/Staff")
        );
        assert_eq!(
            with_user_group("vpn.example.com:8443", "Staff"),
            applied("https://vpn.example.com:8443/Staff")
        );
        assert_eq!(
            with_user_group("vpn.example.com", "a/b"),
            applied("https://vpn.example.com/a/b")
        );
        assert_eq!(
            with_user_group("vpn.example.com", ".."),
            applied("https://vpn.example.com/..")
        );
        assert_eq!(
            with_user_group("vpn.example.com/x", "Staff"),
            UserGroup::ServerHasPath
        );
        assert_eq!(with_user_group("vpn.example.com", "/"), UserGroup::Empty);
        assert_eq!(with_user_group("vpn.example.com", ""), UserGroup::Empty);
        assert_eq!(
            with_user_group("http://h", "Staff"),
            UserGroup::ServerRefused
        );
        for (group, reason) in [
            ("a b", Reason::Whitespace),
            ("a#b", Reason::Fragment),
            ("a?b", Reason::Query),
            ("a;b", Reason::BadPath),
        ] {
            assert_eq!(
                with_user_group("vpn.example.com", group),
                UserGroup::Invalid(FieldError::new(Field::ServerUrl, reason)),
                "{group}"
            );
        }
    }
}
