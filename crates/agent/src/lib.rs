//! The OpenConnect UI Agent: the menu-bar app (event loop on the main thread) and its Helper
//! client (on the tokio runtime, off the main thread), and the opening of its Profile store.

pub mod cli;
mod platform;
pub mod profiles;
pub mod runtime;
pub mod ui;
