//! The `xpc-probe` binary's root (task 051): the probe itself is macOS-only (libxpc,
//! `macos.rs`, task 030.01); on any other OS it prints `xpc-probe: macOS only` to stderr and
//! exits 2.

#[cfg(target_os = "macos")]
mod macos;

#[cfg(target_os = "macos")]
fn main() {
    macos::main();
}

#[cfg(not(target_os = "macos"))]
fn main() {
    use std::io::Write as _;
    let _ = writeln!(std::io::stderr(), "xpc-probe: macOS only");
    std::process::exit(2);
}
