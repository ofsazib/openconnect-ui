//! The OpenConnect UI Agent: the menu-bar app (event loop on the main thread) and its Helper
//! client (on the tokio runtime, off the main thread).

pub mod cli;
mod platform;
pub mod runtime;
pub mod ui;
