//! The pinned paths: the root-owned openconnect copy (task 031) under
//! `/Library/PrivilegedHelperTools/<bundle id>/openconnect/`, which `helper --install-openconnect`
//! writes, and the files in it the Helper names.

/// The directory holding the Helper and the copy.
pub const PRIVILEGED_HELPER_TOOLS: &str = "/Library/PrivilegedHelperTools";

/// The copy root: `/Library/PrivilegedHelperTools/<bundle id>/openconnect`.
pub const COPY_DIR: &str = concat!(
    "/Library/PrivilegedHelperTools/",
    env!("OCUI_BUNDLE_ID"),
    "/openconnect"
);

/// The directories from `/` down to [`COPY_DIR`], in order (the copy check's chain).
pub const COPY_CHAIN: [&str; 4] = [
    "Library",
    "PrivilegedHelperTools",
    env!("OCUI_BUNDLE_ID"),
    "openconnect",
];

/// The openconnect binary in the copy: [`COPY_DIR`]`/bin/openconnect`.
pub const OPENCONNECT: &str = concat!(
    "/Library/PrivilegedHelperTools/",
    env!("OCUI_BUNDLE_ID"),
    "/openconnect/bin/openconnect"
);

/// The vpnc-script in the copy: [`COPY_DIR`]`/etc/vpnc-script`. openconnect runs `--script`
/// through `/bin/sh -c`; this path holds only `A-Z a-z 0-9 / . _ -` (the bundle id's charset is
/// checked by `core/build.rs`).
pub const VPNC_SCRIPT: &str = concat!(
    "/Library/PrivilegedHelperTools/",
    env!("OCUI_BUNDLE_ID"),
    "/openconnect/etc/vpnc-script"
);

/// The vpnc-wrapper in the copy (task 025): [`COPY_DIR`]`/etc/vpnc-wrapper`, a copy of
/// `packaging/vpnc-wrapper.sh`. openconnect's `--script=` always names it; it runs
/// [`VPNC_SCRIPT`], whose path it derives from its own: this path with the suffix
/// `vpnc-wrapper` replaced by `vpnc-script`. Same charset as [`VPNC_SCRIPT`].
pub const VPNC_WRAPPER: &str = concat!(
    "/Library/PrivilegedHelperTools/",
    env!("OCUI_BUNDLE_ID"),
    "/openconnect/etc/vpnc-wrapper"
);

/// The gnutls system priority file in the copy (task 031.02): [`COPY_DIR`]`/etc/gnutls-config`,
/// a copy of `packaging/gnutls-config`. The Helper sets openconnect's
/// `GNUTLS_SYSTEM_PRIORITY_FILE` to this path, so gnutls reads its priorities from the root-owned
/// copy and not from Homebrew's `etc/gnutls/config`.
pub const GNUTLS_CONFIG: &str = concat!(
    "/Library/PrivilegedHelperTools/",
    env!("OCUI_BUNDLE_ID"),
    "/openconnect/etc/gnutls-config"
);

/// The copy's manifest: [`COPY_DIR`]`/manifest.sha256`.
pub const MANIFEST: &str = concat!(
    "/Library/PrivilegedHelperTools/",
    env!("OCUI_BUNDLE_ID"),
    "/openconnect/manifest.sha256"
);

#[cfg(test)]
mod tests {
    use super::*;
    use crate::BUNDLE_ID;

    /// T7 (task 031): the exact paths, the wrapper stem and the charset.
    #[test]
    fn pinned_paths() {
        let root = "/Library/PrivilegedHelperTools/dev.ofsazib.openconnect-ui/openconnect";
        assert_eq!(COPY_DIR, root);
        assert_eq!(OPENCONNECT, format!("{root}/bin/openconnect"));
        assert_eq!(VPNC_SCRIPT, format!("{root}/etc/vpnc-script"));
        assert_eq!(VPNC_WRAPPER, format!("{root}/etc/vpnc-wrapper"));
        assert_eq!(MANIFEST, format!("{root}/manifest.sha256"));
        assert_eq!(GNUTLS_CONFIG, format!("{root}/etc/gnutls-config"));
        assert_eq!(format!("/{}", COPY_CHAIN.join("/")), COPY_DIR);
        // The wrapper's `${0%vpnc-wrapper}vpnc-script` names the vpnc-script beside it.
        let stem = VPNC_WRAPPER.strip_suffix("vpnc-wrapper").unwrap();
        assert_eq!(format!("{stem}vpnc-script"), VPNC_SCRIPT);
        for p in [
            COPY_DIR,
            OPENCONNECT,
            VPNC_SCRIPT,
            VPNC_WRAPPER,
            MANIFEST,
            GNUTLS_CONFIG,
        ] {
            assert!(p.starts_with(&format!(
                "{PRIVILEGED_HELPER_TOOLS}/{BUNDLE_ID}/openconnect"
            )));
            assert!(
                p.chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '/' | '.' | '_' | '-')),
                "{p}"
            );
        }
    }
}
