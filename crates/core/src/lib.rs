//! OS-neutral core of OpenConnect UI.
//!
//! Holds what the Agent and the Helper share: the bundle id, the Agent ⇄ Helper IPC protocol
//! ([`ipc`]), log setup ([`logging`], Unix only), the redaction types ([`redact`]), the Profile
//! model with its `profiles.toml` store ([`profile`], the store on Unix), the Keychain port
//! with the `Password` type ([`credentials`]), the login-item port ([`login_item`]), the
//! openconnect argument builder, pinned paths, version rule, pin rule and output parser
//! ([`openconnect`]), the Helper's Tunnel state machine ([`tunnel`]), the Reconnect policy
//! ([`reconnect`]), the notification rule, texts and authorization gate ([`notify`]), the
//! menu-bar view model ([`ui_model`]), the Settings window's view model
//! ([`settings_model`], Unix: it carries the store's errors), the password prompt's
//! ([`password_prompt`], Unix), the one-time code dialog's ([`otp_prompt`], Unix), the Profile
//! import parsers ([`import`]: `AnyConnect` XML and `openconnect` command lines; its file reader
//! is Unix only), the Server fingerprint trust flow ([`trust_model`]), the app settings file
//! ([`settings`]: the Default Profile, Connect on launch and the Trusted networks; its store on
//! Unix), the connect-on-launch rule ([`launch`]), the Trusted network rule ([`trust`]), the
//! traffic counters ([`traffic`]), the session history ([`history`], Unix: it reads log
//! dates), the global hotkey's shortcut type, toggle rule and debounce ([`hotkey`]), the
//! Helper install model with its `osascript` argument builder ([`helper_setup`]) and the `ocui` ⇄
//! Agent control protocol ([`control`], task 036), the Dock presence rule ([`dock`], task 046), the single-instance claim ([`instance`],
//! task 037), the window theme's appearance and palettes ([`theme`], task 042) and the
//! menu-bar popover's item model, state table and placement ([`popover`], task 043) and the
//! menu-bar item's autosave name and one-shot place check ([`status_item`], task 043.02), the in-app
//! uninstall's confirmation model and post-quit steps ([`uninstall`], task 029.01) and the
//! Helper's self-removal record, decision and fixed paths ([`self_removal`], task 029.01), and what each OS build
//! offers ([`platform`]: [`PlatformCapabilities`], [`Unsupported`], task 051). It depends on
//! no OS crate and no async runtime, so its tests run on any Unix machine.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

pub mod control;
pub mod credentials;
pub mod dock;
pub mod helper_setup;
#[cfg(unix)]
pub mod history;
pub mod hotkey;
pub mod import;
pub mod instance;
pub mod ipc;
pub mod killswitch;
pub mod launch;
#[cfg(unix)]
pub mod logging;
pub mod login_item;
pub mod netwatch;
pub mod notify;
pub mod openconnect;
pub mod otp_auto;
#[cfg(unix)]
pub mod otp_prompt;
#[cfg(unix)]
pub mod password_prompt;
pub mod platform;
pub mod popover;
pub mod profile;
pub mod reconnect;
pub mod redact;
pub mod self_removal;
pub mod settings;
#[cfg(unix)]
pub mod settings_model;
pub mod status_item;
pub mod theme;
pub mod totp;
pub mod traffic;
pub mod trust;
pub mod trust_model;
pub mod tunnel;
pub mod ui_model;
pub mod uninstall;

pub use platform::{PlatformCapabilities, Unsupported};

/// The app's bundle id, read at build time from `[workspace.metadata.app] bundle-id` in the
/// workspace `Cargo.toml` (the one place it is written).
pub const BUNDLE_ID: &str = env!("OCUI_BUNDLE_ID");

/// The Developer ID team id, read at build time from `[workspace.metadata.app] team-id` in the
/// workspace `Cargo.toml`: empty (a dev build) or 10 characters of `A-Z0-9` (`build.rs` refuses
/// anything else).
pub const TEAM_ID: &str = env!("OCUI_TEAM_ID");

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
