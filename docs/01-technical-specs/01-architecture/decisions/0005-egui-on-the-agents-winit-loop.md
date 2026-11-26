# 5. egui on the Agent's own winit loop

- Status: accepted
- Date: 2026-11-26

## Context

ADR 0002 chose `eframe`/`egui`, but `eframe` owns its event loop: it needs an
`EventLoop<eframe::UserEvent>`, makes its window at start and ends the loop when that window
closes. The Agent already runs one winit loop for the tray and opens windows on demand.

## Decision

Windows use `egui` with `egui-winit` (AccessKit) and `egui-wgpu`/`wgpu` (Metal) on the Agent's
own loop; each window is made on demand and dropped on close (`platform/egui_window.rs`). This
supersedes ADR 0002's `eframe` choice; egui stays. `egui_glow` was rejected: its GL setup needs
`unsafe`, which the workspace forbids.

## Consequences

- No `eframe`; `wgpu` is a new dependency; no `unsafe` in the workspace.
- **Revisit trigger:** the windows need native accessibility or a look egui can't reach.
