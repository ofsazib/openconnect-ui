//! The Agent's OS calls. Only this module touches the OS directly.

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
pub use macos::event_loop;

#[cfg(not(target_os = "macos"))]
compile_error!(
    "the agent's platform module has only a macOS adapter (event_loop); add one for this OS"
);
