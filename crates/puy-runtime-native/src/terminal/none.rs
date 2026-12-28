//! WASI has no way to change a terminal or to ask its size.

use std::io::{self, IsTerminal};

use puy_host::{RawMode, STDIN_NOT_TERMINAL, TerminalSize};

pub(super) enum Saved {}

pub(super) fn size() -> Option<TerminalSize> {
    None
}

pub(super) fn save() -> Result<Saved, &'static str> {
    Err(if io::stdin().is_terminal() {
        "raw mode is not supported on this target"
    } else {
        STDIN_NOT_TERMINAL
    })
}

pub(super) fn set_raw(saved: &Saved, _mode: RawMode) -> io::Result<()> {
    match *saved {}
}

pub(super) fn may_change() -> bool {
    false
}

pub(super) fn restore(saved: &Saved) {
    match *saved {}
}
