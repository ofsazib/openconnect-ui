# 4. Licence exception for egui's bundled fonts

- Status: accepted
- Date: 2026-11-26

## Context

egui's `default_fonts` feature pulls `epaint_default_fonts`, licensed `(MIT OR Apache-2.0) AND
OFL-1.1 AND Ubuntu-font-1.0`; neither font licence is on the `deny.toml` allow-list, and egui
draws no text without a font.

## Decision

`deny.toml` allows `OFL-1.1` and `Ubuntu-font-1.0` for the crate `epaint_default_fonts` only
(a `[[licenses.exceptions]]` entry); the global allow-list is unchanged. Loading a macOS system
font at run time was rejected: it ties the window and its tests to a font file path.

## Consequences

- The fonts are embedded in the Agent binary under their own permissive licences.
- **Revisit trigger:** egui drops or relicenses its bundled fonts.
