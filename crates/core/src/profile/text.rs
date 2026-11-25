//! The free-text fields: `name`, `username`, `auth_group`. Each is a newtype whose only
//! constructor is its `TryFrom<&str>` check; `Debug` prints `<redacted>`, so a value never reaches
//! a log through `{:?}`.

use std::fmt;

use super::field::{Field, FieldError, Reason};

/// Most chars in a Profile name.
pub const MAX_NAME_CHARS: usize = 64;
/// Most chars in a username.
pub const MAX_USERNAME_CHARS: usize = 256;
/// Most chars in an auth group.
pub const MAX_AUTH_GROUP_CHARS: usize = 128;

/// Checks length (in chars, 1..=`max`), control characters (`char::is_control`) and, when
/// `no_leading_dash`, a leading `-`.
fn check(value: &str, field: Field, max: usize, no_leading_dash: bool) -> Result<(), FieldError> {
    let err = |reason| Err(FieldError::new(field, reason));
    if value.is_empty() {
        return err(Reason::Empty);
    }
    if value.chars().count() > max {
        return err(Reason::TooLong);
    }
    if value.chars().any(char::is_control) {
        return err(Reason::ControlChar);
    }
    if no_leading_dash && value.starts_with('-') {
        return err(Reason::LeadingDash);
    }
    Ok(())
}

macro_rules! text_type {
    ($(#[$doc:meta])* $name:ident, $field:expr, $max:expr, $dash:expr) => {
        $(#[$doc])*
        #[derive(Clone, PartialEq, Eq, Hash)]
        pub struct $name(String);

        impl $name {
            /// The value.
            #[must_use]
            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl TryFrom<&str> for $name {
            type Error = FieldError;

            fn try_from(value: &str) -> Result<Self, FieldError> {
                check(value, $field, $max, $dash)?;
                Ok(Self(value.to_owned()))
            }
        }

        impl fmt::Debug for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(concat!(stringify!($name), "(<redacted>)"))
            }
        }
    };
}

text_type!(
    /// A Profile name: 1–64 chars, no control characters, unique among Profiles ignoring case
    /// (the store checks uniqueness through [`ProfileName::key`]).
    ProfileName,
    Field::Name,
    MAX_NAME_CHARS,
    false
);
text_type!(
    /// A username: 1–256 chars, no control characters, no leading `-`.
    Username,
    Field::Username,
    MAX_USERNAME_CHARS,
    true
);
text_type!(
    /// An auth group: 1–128 chars, no control characters, no leading `-`.
    AuthGroup,
    Field::AuthGroup,
    MAX_AUTH_GROUP_CHARS,
    true
);

impl ProfileName {
    /// The uniqueness key: `str::to_lowercase` of the name.
    #[must_use]
    pub fn key(&self) -> String {
        self.0.to_lowercase()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profile::test_shapes::{CONTROL_CHARS, LEADING_DASH};

    #[allow(
        clippy::needless_pass_by_value,
        reason = "takes the constructor's result as is"
    )]
    fn reason<T>(r: Result<T, FieldError>) -> (Field, Reason) {
        match r {
            Ok(_) => panic!("accepted"),
            Err(e) => (e.field, e.reason),
        }
    }

    #[test]
    fn name_length_boundaries() {
        for ok in ["a".repeat(64), "é".repeat(64), "a".to_owned()] {
            assert_eq!(ProfileName::try_from(ok.as_str()).unwrap().as_str(), ok);
        }
        assert_eq!(
            reason(ProfileName::try_from("")),
            (Field::Name, Reason::Empty)
        );
        for bad in ["a".repeat(65), "é".repeat(65)] {
            assert_eq!(
                reason(ProfileName::try_from(bad.as_str())),
                (Field::Name, Reason::TooLong)
            );
        }
    }

    #[test]
    fn text_fields_refuse_control_chars() {
        type Check = fn(&str) -> Result<(), FieldError>;
        let fields: [(Field, Check); 3] = [
            (Field::Name, |v| ProfileName::try_from(v).map(drop)),
            (Field::Username, |v| Username::try_from(v).map(drop)),
            (Field::AuthGroup, |v| AuthGroup::try_from(v).map(drop)),
        ];
        for (field, f) in fields {
            for c in CONTROL_CHARS {
                let v = format!("ab{c}cd");
                assert_eq!(
                    f(&v),
                    Err(FieldError::new(field, Reason::ControlChar)),
                    "{field} {c:?}"
                );
            }
        }
    }

    #[test]
    fn username_and_auth_group_refuse_leading_dash() {
        for v in LEADING_DASH {
            assert_eq!(
                reason(Username::try_from(v)),
                (Field::Username, Reason::LeadingDash)
            );
            assert_eq!(
                reason(AuthGroup::try_from(v)),
                (Field::AuthGroup, Reason::LeadingDash)
            );
        }
        assert!(Username::try_from("x-y").is_ok());
        assert!(AuthGroup::try_from("x-y").is_ok());
        assert!(ProfileName::try_from("-x").is_ok());
    }

    #[test]
    fn username_and_auth_group_length_boundaries() {
        assert!(Username::try_from("u").is_ok());
        assert!(Username::try_from("u".repeat(256).as_str()).is_ok());
        assert_eq!(
            reason(Username::try_from("")),
            (Field::Username, Reason::Empty)
        );
        assert_eq!(
            reason(Username::try_from("u".repeat(257).as_str())),
            (Field::Username, Reason::TooLong)
        );
        assert!(AuthGroup::try_from("g".repeat(128).as_str()).is_ok());
        assert_eq!(
            reason(AuthGroup::try_from("g".repeat(129).as_str())),
            (Field::AuthGroup, Reason::TooLong)
        );
        assert_eq!(
            reason(AuthGroup::try_from("")),
            (Field::AuthGroup, Reason::Empty)
        );
    }

    #[test]
    fn name_key_ignores_case() {
        let a = ProfileName::try_from("Work").unwrap();
        let b = ProfileName::try_from("WORK").unwrap();
        assert_eq!(a.key(), b.key());
    }
}
