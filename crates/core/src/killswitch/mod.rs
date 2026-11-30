//! The kill switch (task 032): pf rules that block traffic outside the Tunnel while a
//! Profile with `kill_switch = true` is meant to be connected.
//!
//! OS-neutral parts only: the typed addresses ([`addr`]), the rule builder ([`rules`]), the
//! closed list of pfctl commands and the pf token ([`pf`]), the state-file codec ([`state`])
//! and the sequencing of every operation over the [`controller::PfOps`] port
//! ([`controller`]). The Helper's `platform` module runs pfctl and sysctl and reads the
//! interfaces and the state file behind that port.

pub mod addr;
pub mod controller;
pub mod pf;
pub mod rules;
pub mod state;

use std::time::Duration;

use serde::{Deserialize, Serialize};

pub use addr::{AddrRefusal, ArmHost, Gateway, GatewaySet, LanNet};
pub use controller::{ArmOutcome, ArmRequest, Controller, KillSwitchError, PfOps, StateRead};
pub use pf::{BadToken, PfCommand, PfError, PfOutput, Token};
pub use rules::{RuleInput, Rules};
pub use state::{BootId, StateRecord, Tampered};

/// The pf anchor the rules are loaded into: a sub-anchor of `com.apple`, which macOS's default
/// `/etc/pf.conf` evaluates (`anchor "com.apple/*"`) without editing system files.
pub const ANCHOR: &str = concat!("com.apple/250.", env!("OCUI_BUNDLE_ID"));

/// The pfctl the Helper runs in production.
pub const PFCTL: &str = "/sbin/pfctl";

/// The sysctl the Helper runs in production, only with [`SYSCTL_BOOT_ID`].
pub const SYSCTL: &str = "/usr/sbin/sysctl";

/// sysctl's whole argv (after the program): the current boot's session UUID.
pub const SYSCTL_BOOT_ID: [&str; 2] = ["-n", "kern.bootsessionuuid"];

/// Most gateway addresses passed (the rest are dropped).
pub const MAX_GATEWAYS: usize = 16;

/// Most local subnets passed with `allow_lan` (the rest are dropped).
pub const MAX_LAN_NETS: usize = 16;

/// The Tunnel interfaces passed: `utun0` to `utun63`.
pub const UTUN_COUNT: u8 = 64;

/// The time budget of one kill-switch operation (resolve, every pfctl run and the state write).
pub const KILLSWITCH_DEADLINE: Duration = Duration::from_secs(5);

/// How long a `Connect`'s start task waits for its arm reply (one queued operation ahead of
/// it plus its own, with margin).
pub const ARM_WAIT: Duration = Duration::from_secs(12);

/// Largest state file read, and largest pfctl / sysctl output kept per stream.
pub const MAX_STATE_BYTES: usize = 4096;

/// The kill switch as the Helper reports it in `Status` and `KillSwitchChanged`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum KillSwitchStatus {
    /// The rules are loaded and pf is enabled with the Helper's reference.
    Active,
    /// No kill switch.
    Inactive,
    /// The state file says active but restoring the rules failed (pf not enabled by the
    /// Helper, or the anchor not loaded): traffic may leave outside the Tunnel. Retried on the
    /// next `Kick` or `Connect`.
    Degraded,
}

#[cfg(test)]
mod tests {
    use super::{ANCHOR, KillSwitchStatus};

    #[test]
    fn anchor_is_the_bundle_sub_anchor_of_com_apple() {
        assert_eq!(ANCHOR, "com.apple/250.dev.ofsazib.openconnect-ui");
    }

    #[test]
    fn status_wire_names_are_the_closed_list() {
        for (s, text) in [
            (KillSwitchStatus::Active, "\"Active\""),
            (KillSwitchStatus::Inactive, "\"Inactive\""),
            (KillSwitchStatus::Degraded, "\"Degraded\""),
        ] {
            assert_eq!(serde_json::to_string(&s).unwrap(), text);
            assert_eq!(serde_json::from_str::<KillSwitchStatus>(text).unwrap(), s);
        }
        for bad in ["\"Blocked\"", "\"degraded\"", "\"\"", "1", "null"] {
            assert!(
                serde_json::from_str::<KillSwitchStatus>(bad).is_err(),
                "{bad}"
            );
        }
    }
}
