//! Clash renaming: `<name>`, else `<name> (imported)`, `<name> (imported 2)`, … — the first
//! whose case-folded key ([`ProfileName::key`]) neither a saved Profile nor an earlier name of
//! the batch uses, with the base cut so the whole name stays within 64 chars.

use std::collections::HashSet;

use crate::profile::{MAX_NAME_CHARS, MAX_PROFILES, Profile, ProfileName};

/// The names `names` get when added after `existing`, in order; `None` for a name 001 refuses or
/// one that finds no free name within `MAX_PROFILES + 1` tries.
#[must_use]
pub fn import_names(existing: &[Profile], names: &[&str]) -> Vec<Option<ProfileName>> {
    let mut taken: HashSet<String> = existing.iter().map(|p| p.fields().name().key()).collect();
    names
        .iter()
        .map(|name| {
            ProfileName::try_from(*name).ok()?;
            let found = (0..=MAX_PROFILES + 1).find_map(|n| {
                let suffix = match n {
                    0 => String::new(),
                    1 => " (imported)".to_owned(),
                    n => format!(" (imported {n})"),
                };
                let room = MAX_NAME_CHARS.saturating_sub(suffix.chars().count());
                let base: String = name.chars().take(room).collect();
                let candidate = ProfileName::try_from(format!("{base}{suffix}").as_str()).ok()?;
                (!taken.contains(&candidate.key())).then_some(candidate)
            });
            if let Some(n) = &found {
                taken.insert(n.key());
            }
            found
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profile::{ProfileFields, ProfileId, ProfileInput};

    fn saved(name: &str) -> Profile {
        let fields = ProfileFields::parse(&ProfileInput {
            name: name.into(),
            server_url: "vpn.example.com".into(),
            username: "u".into(),
            ..ProfileInput::default()
        })
        .unwrap();
        Profile::new(ProfileId::new_v4(), fields)
    }

    fn names(existing: &[Profile], new: &[&str]) -> Vec<String> {
        import_names(existing, new)
            .into_iter()
            .map(|n| n.unwrap().as_str().to_owned())
            .collect()
    }

    /// T36: clash names.
    #[test]
    fn clash_names() {
        assert_eq!(names(&[], &["Work"]), ["Work"]);
        assert_eq!(names(&[saved("Work")], &["Work"]), ["Work (imported)"]);
        assert_eq!(
            names(&[saved("Work"), saved("Work (imported)")], &["Work"]),
            ["Work (imported 2)"]
        );
        assert_eq!(names(&[saved("work")], &["WORK"]), ["WORK (imported)"]);
        assert_eq!(names(&[], &["VPN", "vpn"]), ["VPN", "vpn (imported)"]);
        assert_eq!(
            names(&[saved("Work")], &["Work", "Work"]),
            ["Work (imported)", "Work (imported 2)"]
        );
        let long = "é".repeat(64);
        let got = names(&[saved(&long)], &[&long]);
        assert_eq!(got[0].chars().count(), 64);
        assert!(got[0].ends_with(" (imported)"));
        assert_eq!(import_names(&[], &[""]), [None]);
    }
}
