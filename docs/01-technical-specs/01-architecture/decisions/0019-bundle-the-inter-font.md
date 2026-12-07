# 19. Bundle the Inter font (OFL-1.1) in the Agent

- Status: accepted
- Date: 2026-12-06

## Context

Spec A5's visual refresh needs an Inter-like text face with real 600-weight titles; egui has no synthetic bold, its default face (Ubuntu-Light) has one weight, and ADR 0004 rejected loading the macOS system font at run time (task 045).

## Decision

The Agent embeds subsets of Inter 4.1 Regular and SemiBold (`crates/agent/assets/inter-*.ttf`, SIL Open Font License 1.1, no Reserved Font Name), first in egui's proportional chain and as the `ocui-strong` family; the licence text ships in `Contents/Resources/THIRD-PARTY.md` (`packaging/third-party-header.md` → `## Fonts`), checked by `tests/build_config.rs`. The `deny.toml` allow-list is unchanged: the font is an asset, not a crate.

## Consequences

- About 100 KB more in the Agent binary; glyphs outside the kept ranges fall back to egui's default chain.
- **Revisit trigger:** Inter's licence changes, or egui gains a way to use the system font that ADR 0004's objection doesn't apply to.
