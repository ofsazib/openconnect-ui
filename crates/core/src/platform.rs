//! What each OS build offers (task 051, ADR 0020): [`PlatformCapabilities`], one `bool` per
//! feature the macOS build has and the Linux build hides, and [`Unsupported`], what the Linux
//! stubs of the platform modules return.
//!
//! [`PlatformCapabilities::current`] is the one `cfg(target_os)` in `core`: `macos` →
//! [`PlatformCapabilities::MACOS`], every other OS → [`PlatformCapabilities::LINUX`] (the all-false
//! set). No UI model reads it yet (tasks 053, 054 hide rows by it).

/// Which features the build offers (closed list of five, one `bool` each).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "ADR 0020 fixes one plain bool per feature"
)]
pub struct PlatformCapabilities {
    /// The kill switch (pf on macOS).
    pub kill_switch: bool,
    /// Trusted networks (the Wi-Fi name through CoreWLAN).
    pub trusted_networks: bool,
    /// Open at login (`SMAppService`).
    pub launch_at_login: bool,
    /// The global toggle shortcut.
    pub global_hotkey: bool,
    /// The update check.
    pub update_check: bool,
}

impl PlatformCapabilities {
    /// The macOS build: every feature present.
    pub const MACOS: Self = Self {
        kill_switch: true,
        trusted_networks: true,
        launch_at_login: true,
        global_hotkey: true,
        update_check: true,
    };

    /// The Linux build (and every OS other than macOS): no feature present.
    pub const LINUX: Self = Self {
        kill_switch: false,
        trusted_networks: false,
        launch_at_login: false,
        global_hotkey: false,
        update_check: false,
    };

    /// This build's set: [`Self::MACOS`] on macOS, else [`Self::LINUX`].
    #[must_use]
    pub const fn current() -> Self {
        #[cfg(target_os = "macos")]
        {
            Self::MACOS
        }
        #[cfg(not(target_os = "macos"))]
        {
            Self::LINUX
        }
    }
}

/// What a Linux stub of a platform module returns where the type is ours (task 051).
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("not supported on this OS yet")]
pub struct Unsupported;

#[cfg(test)]
mod tests {
    use super::*;

    /// T6: the macOS set has all five features, the Linux set none (an exhaustive destructure: a
    /// new field breaks this test).
    #[test]
    fn macos_has_every_feature_and_linux_none() {
        let PlatformCapabilities {
            kill_switch,
            trusted_networks,
            launch_at_login,
            global_hotkey,
            update_check,
        } = PlatformCapabilities::MACOS;
        assert!(
            kill_switch && trusted_networks && launch_at_login && global_hotkey && update_check
        );
        let PlatformCapabilities {
            kill_switch,
            trusted_networks,
            launch_at_login,
            global_hotkey,
            update_check,
        } = PlatformCapabilities::LINUX;
        assert!(
            !kill_switch
                && !trusted_networks
                && !launch_at_login
                && !global_hotkey
                && !update_check
        );
    }

    /// T6: a macOS build reports the macOS set.
    #[cfg(target_os = "macos")]
    #[test]
    fn current_is_macos_on_macos() {
        assert_eq!(PlatformCapabilities::current(), PlatformCapabilities::MACOS);
    }

    /// T6: the whole `Unsupported` message.
    #[test]
    fn unsupported_message() {
        assert_eq!(Unsupported.to_string(), "not supported on this OS yet");
    }
}
