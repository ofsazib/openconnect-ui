//! The check a candidate passes at Read: 001's own field types, in the key order of
//! [`ProfileFields::parse`](crate::profile::ProfileFields::parse), with `username` checked only
//! when the source gave one (a candidate without one takes the sheet's shared username before
//! `Import`, where `ProfileFields::parse` runs on the whole input).

use crate::profile::{
    AuthGroup, FieldError, Fingerprint, ProfileInput, ProfileName, Protocol, ReconnectTimeout,
    ServerUrl, Username,
};

/// Checks every field of `input` with 001's types; an empty `username` is not checked.
///
/// # Errors
///
/// The [`FieldError`] of the first refused field.
pub fn check_candidate(input: &ProfileInput) -> Result<(), FieldError> {
    ProfileName::try_from(input.name.as_str())?;
    ServerUrl::try_from(input.server_url.as_str())?;
    if let Some(p) = input.protocol.as_deref() {
        Protocol::try_from(p)?;
    }
    if !input.username.is_empty() {
        Username::try_from(input.username.as_str())?;
    }
    if let Some(g) = input.auth_group.as_deref() {
        AuthGroup::try_from(g)?;
    }
    if let Some(t) = input.reconnect_timeout_secs {
        ReconnectTimeout::try_from(t)?;
    }
    if let Some(f) = input.server_fingerprint.as_deref() {
        Fingerprint::try_from(f)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profile::test_shapes::refused_field_shapes;
    use crate::profile::{Field, ProfileFields, Reason};

    fn base() -> ProfileInput {
        ProfileInput {
            name: "Work".into(),
            server_url: "vpn.example.com".into(),
            username: "alice".into(),
            ..ProfileInput::default()
        }
    }

    fn with(field: Field, value: &str) -> ProfileInput {
        let mut i = base();
        match field {
            Field::Name => i.name = value.into(),
            Field::ServerUrl => i.server_url = value.into(),
            Field::Protocol => i.protocol = Some(value.into()),
            Field::Username => i.username = value.into(),
            Field::AuthGroup => i.auth_group = Some(value.into()),
            Field::ServerFingerprint => i.server_fingerprint = Some(value.into()),
            _ => unreachable!("not a shape field"),
        }
        i
    }

    /// T35: with a username, `check_candidate` refuses exactly what `ProfileFields::parse` does.
    #[test]
    fn check_candidate_matches_001() {
        assert_eq!(check_candidate(&base()), Ok(()));
        for (field, value, _) in refused_field_shapes() {
            let i = with(field, &value);
            assert_eq!(
                check_candidate(&i),
                ProfileFields::parse(&i).map(drop),
                "{field} {value:?}"
            );
        }
        for t in [9, 10, 3600, 3601] {
            let mut i = base();
            i.reconnect_timeout_secs = Some(t);
            assert_eq!(
                check_candidate(&i),
                ProfileFields::parse(&i).map(drop),
                "{t}"
            );
        }
    }

    /// T35: without a username the other fields are still checked in key order.
    #[test]
    fn check_candidate_skips_only_an_empty_username() {
        let mut i = base();
        i.username = String::new();
        assert_eq!(check_candidate(&i), Ok(()));
        assert_eq!(
            ProfileFields::parse(&i),
            Err(FieldError::new(Field::Username, Reason::Empty))
        );
        i.auth_group = Some("-x".into());
        assert_eq!(
            check_candidate(&i),
            Err(FieldError::new(Field::AuthGroup, Reason::LeadingDash))
        );
        i.server_url = "http://h".into();
        assert_eq!(
            check_candidate(&i),
            Err(FieldError::new(Field::ServerUrl, Reason::Scheme))
        );
    }
}
