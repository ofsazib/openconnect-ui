//! `ocui`, the OpenConnect UI command-line companion (task 036, FR-CLI-001).
//!
//! `status` and `disconnect` (when the app is not running) go straight to the Helper over its
//! XPC Mach service through the Agent library's `HelperEndpoint` ([`helper`], ADR 0014);
//! `list`, `connect` and `disconnect` (when the app runs) go to the running Agent over its
//! control socket ([`app_link`], `ocui_core::control`). [`run`] is the OS-neutral command logic
//! over both ports; [`output`] prints it. Exit statuses: 0 ok, 1 failed, 2 usage (clap), 3 the
//! Agent is not running (`list`, `connect`), 4 the Helper is not running.

#![forbid(unsafe_code)]

pub mod app_link;
pub mod args;
pub mod helper;
pub mod output;
pub mod run;
