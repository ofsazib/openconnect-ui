//! The pinned paths: root-owned copies made by `make helper-install`, named after the bundle id.

/// The directory holding the Helper and the pinned copies.
pub const PRIVILEGED_HELPER_TOOLS: &str = "/Library/PrivilegedHelperTools";

/// The pinned openconnect copy: `/Library/PrivilegedHelperTools/<bundle id>.openconnect`.
pub const OPENCONNECT: &str = concat!(
    "/Library/PrivilegedHelperTools/",
    env!("OCUI_BUNDLE_ID"),
    ".openconnect"
);

/// The pinned vpnc-script copy: `/Library/PrivilegedHelperTools/<bundle id>.vpnc-script`.
/// openconnect runs `--script` through `/bin/sh -c`; this path holds only `A-Z a-z 0-9 / . _ -`
/// (the bundle id's charset is checked by `core/build.rs`).
pub const VPNC_SCRIPT: &str = concat!(
    "/Library/PrivilegedHelperTools/",
    env!("OCUI_BUNDLE_ID"),
    ".vpnc-script"
);

#[cfg(test)]
mod tests {
    use super::*;
    use crate::BUNDLE_ID;

    #[test]
    fn pinned_paths() {
        assert_eq!(
            OPENCONNECT,
            "/Library/PrivilegedHelperTools/dev.ofsazib.openconnect-ui.openconnect"
        );
        assert_eq!(
            VPNC_SCRIPT,
            "/Library/PrivilegedHelperTools/dev.ofsazib.openconnect-ui.vpnc-script"
        );
        for p in [OPENCONNECT, VPNC_SCRIPT] {
            assert!(p.starts_with(&format!("{PRIVILEGED_HELPER_TOOLS}/{BUNDLE_ID}.")));
            assert!(
                p.chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '/' | '.' | '_' | '-')),
                "{p}"
            );
        }
    }
}
