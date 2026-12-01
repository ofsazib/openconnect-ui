# Third-party software in OpenConnect UI

OpenConnect UI ships its own copy of [OpenConnect](https://www.infradead.org/openconnect/) and the
libraries it loads, in `Contents/Helpers/openconnect/` (`bin/openconnect`, `lib/*.dylib`,
`etc/vpnc-script`, `etc/vpnc-wrapper`, `etc/gnutls-config`). They are taken from Homebrew's builds on the build
machine with three changes: each library's install name and load commands are rewritten to
`@loader_path/…` (with `install_name_tool`); the compiled-in paths marked `patch` in
`packaging/bundled-paths.txt` (p11-kit's configuration and module paths, gnutls' `pkcs11.conf`,
CA file and priority file, openconnect's default vpnc-script) are overwritten in place with `/System/ocui-none`, a path that
does not exist, which has the effect of building with those paths set to it; and each file is
re-signed. The table below lists every bundled file, its component, version and licence, and
where its source code is.
The licence texts are in each component's source archive.

## Dynamic linking and replacing a library

openconnect and every library are separate, dynamically linked files (ADR
[0014](https://github.com/ofsazib/openconnect-ui/blob/main/docs/01-technical-specs/01-architecture/decisions/0014-ship-lgpl-openconnect-dynamically-linked.md)).
To use a modified version of an LGPL library, build it for the same architecture, replace the
file of the same name in `Contents/Helpers/openconnect/lib/` (or `bin/openconnect`), re-sign the
app ad-hoc (`codesign --force --deep --sign - "OpenConnect UI.app"`), and reinstall the Helper:
the install copies the files into `/Library/PrivilegedHelperTools/<bundle id>/openconnect/` and
records their SHA-256 in its manifest, which the Helper checks before each run. A file replaced
this way is installed as it is: the path overwrite above is applied only by the bundle step.

## Written offer

For three years after each release, the maintainers of OpenConnect UI will give anyone who asks
the complete corresponding source code of every LGPL- or GPL-licensed component listed below,
in the exact version shipped, for no more than the cost of providing it. Ask through the issues of
<https://github.com/ofsazib/openconnect-ui>. The source archives named in the table are the ones
the bundled builds were made from.

## Bundled files

| File | Component | Version | Licence | Source |
| --- | --- | --- | --- | --- |
