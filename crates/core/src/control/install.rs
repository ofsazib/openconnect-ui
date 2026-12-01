//! The Settings window's `Command-line tool` row (task 036): the command that links `ocui` from
//! the running app bundle into `~/.local/bin`.

use std::path::{Component, Path};

/// The command's link target, as the row shows it.
pub const LINK_PATH: &str = "~/.local/bin/ocui";

/// `true` for a byte the command may hold inside its double quotes (closed list): ASCII letters
/// and digits, space, `/`, `.`, `_`, `-`, `+`, `,`, `(` and `)`. None of them is special to sh,
/// bash or zsh inside double quotes.
const fn allowed(b: u8) -> bool {
    b.is_ascii_alphanumeric()
        || matches!(
            b,
            b' ' | b'/' | b'.' | b'_' | b'-' | b'+' | b',' | b'(' | b')'
        )
}

/// `ln -s "<app>/Contents/MacOS/ocui" ~/.local/bin/ocui` for the Agent executable `exe`, when
/// `exe` is `<app>.app/Contents/MacOS/<name>` with `<app>` absolute and every byte of the path
/// in the allowed list; `None` otherwise (a build outside a bundle, a relative path, or a
/// character outside the list: the row then shows a note instead).
#[must_use]
pub fn ln_command(exe: &Path) -> Option<String> {
    if !exe.is_absolute() {
        return None;
    }
    let macos = exe.parent()?;
    let contents = macos.parent()?;
    let app = contents.parent()?;
    let named = |p: &Path, name: &str| p.file_name().is_some_and(|n| n == name);
    if !named(macos, "MacOS") || !named(contents, "Contents") {
        return None;
    }
    if !app
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("app"))
    {
        return None;
    }
    if app
        .components()
        .any(|c| matches!(c, Component::ParentDir | Component::CurDir))
    {
        return None;
    }
    let target = macos.join("ocui");
    let text = target.to_str()?;
    if !text.bytes().all(allowed) {
        return None;
    }
    Some(format!("ln -s \"{text}\" {LINK_PATH}"))
}
