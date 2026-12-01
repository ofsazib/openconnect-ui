# 17. Menu-bar popover window instead of the `muda` menu

- Status: accepted
- Date: 2026-12-01

## Context

Spec A3 asks for a menu-bar status card with switches and status dots; a native `muda` menu can draw only text items, check marks and separators.

## Decision

A tray-icon click opens a borderless egui window placed under the icon (closed by a second click, Esc or focus loss) that renders the same items as the old menu and sends the same `UiCommand` messages; it is not an `NSPopover`, so no new `unsafe` interop is needed. Trade-off: no arrow pointer or translucent material, and the window must handle placement, focus and keyboard reach itself.
