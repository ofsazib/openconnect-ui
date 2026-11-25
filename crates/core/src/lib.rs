//! OS-neutral core of OpenConnect UI.
//!
//! Holds the bundle id, the Agent ⇄ Helper IPC protocol ([`ipc`]) and the Profile model with its
//! `profiles.toml` store ([`profile`], the store on Unix). It depends on no OS crate and no async
//! runtime, so its tests run on any Unix machine.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

pub mod ipc;
pub mod profile;

/// The app's bundle id, read at build time from `[workspace.metadata.app] bundle-id` in the
/// workspace `Cargo.toml` (the one place it is written).
pub const BUNDLE_ID: &str = env!("OCUI_BUNDLE_ID");

#[cfg(test)]
mod tests {
    use super::BUNDLE_ID;

    #[test]
    fn bundle_id_comes_from_workspace_metadata() {
        let text =
            std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../Cargo.toml"))
                .unwrap();
        let doc: toml::Table = toml::from_str(&text).unwrap();
        let in_manifest = doc["workspace"]["metadata"]["app"]["bundle-id"]
            .as_str()
            .unwrap();
        assert_eq!(BUNDLE_ID, "dev.ofsazib.openconnect-ui");
        assert_eq!(BUNDLE_ID, in_manifest);
    }
}
