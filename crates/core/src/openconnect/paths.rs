//! The pinned paths: the root-owned openconnect and vpnc-script copies and the vpnc-wrapper that
//! `make helper-install` makes, named after the bundle id.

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

/// The pinned vpnc-wrapper (task 025): `/Library/PrivilegedHelperTools/<bundle id>.vpnc-wrapper`,
/// a copy of `packaging/vpnc-wrapper.sh`. openconnect's `--script=` always names it; it runs the
/// pinned [`VPNC_SCRIPT`], whose path it derives from its own: this path with the suffix
/// `vpnc-wrapper` replaced by `vpnc-script`. Same charset as [`VPNC_SCRIPT`].
pub const VPNC_WRAPPER: &str = concat!(
    "/Library/PrivilegedHelperTools/",
    env!("OCUI_BUNDLE_ID"),
    ".vpnc-wrapper"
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
        assert_eq!(
            VPNC_WRAPPER,
            "/Library/PrivilegedHelperTools/dev.ofsazib.openconnect-ui.vpnc-wrapper"
        );
        // T13 (D7): the wrapper's `${0%vpnc-wrapper}vpnc-script` names the pinned vpnc-script.
        let stem = VPNC_WRAPPER.strip_suffix("vpnc-wrapper").unwrap();
        assert_eq!(format!("{stem}vpnc-script"), VPNC_SCRIPT);
        for p in [OPENCONNECT, VPNC_SCRIPT, VPNC_WRAPPER] {
            assert!(p.starts_with(&format!("{PRIVILEGED_HELPER_TOOLS}/{BUNDLE_ID}.")));
            assert!(
                p.chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '/' | '.' | '_' | '-')),
                "{p}"
            );
        }
    }
}
