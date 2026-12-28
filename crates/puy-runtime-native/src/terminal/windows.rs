use std::collections::VecDeque;
use std::io;
use std::sync::Mutex;

use puy_host::{RawMode, STDIN_NOT_TERMINAL, TerminalSize};
use windows_sys::Win32::Foundation::HANDLE;
use windows_sys::Win32::System::Console::{
    CONSOLE_MODE, CONSOLE_SCREEN_BUFFER_INFO, ENABLE_ECHO_INPUT, ENABLE_LINE_INPUT,
    ENABLE_PROCESSED_INPUT, ENABLE_VIRTUAL_TERMINAL_INPUT, GetConsoleMode,
    GetConsoleScreenBufferInfo, GetStdHandle, ReadConsoleW, STD_ERROR_HANDLE, STD_INPUT_HANDLE,
    STD_OUTPUT_HANDLE, SetConsoleMode,
};

pub(super) type Saved = CONSOLE_MODE;

pub(super) fn size() -> Option<TerminalSize> {
    [STD_OUTPUT_HANDLE, STD_ERROR_HANDLE]
        .into_iter()
        .find_map(|stream| {
            // SAFETY: the call fills in the record, which has no invalid values.
            let window = unsafe {
                let mut info = std::mem::zeroed::<CONSOLE_SCREEN_BUFFER_INFO>();
                if GetConsoleScreenBufferInfo(GetStdHandle(stream), &mut info) == 0 {
                    return None;
                }
                info.srWindow
            };
            let length = |first: i16, last: i16| {
                u16::try_from(i32::from(last) - i32::from(first) + 1).unwrap_or(0)
            };
            Some(TerminalSize {
                columns: length(window.Left, window.Right),
                rows: length(window.Top, window.Bottom),
            })
        })
}

fn stdin() -> HANDLE {
    // SAFETY: a plain call. An absent handle fails in the calls that use it.
    unsafe { GetStdHandle(STD_INPUT_HANDLE) }
}

/// How the console of standard input is set, or the message of why it is none.
pub(super) fn save() -> Result<Saved, &'static str> {
    let mut mode = 0;
    // SAFETY: the call writes the mode.
    if unsafe { GetConsoleMode(stdin(), &mut mode) } == 0 {
        return Err(STDIN_NOT_TERMINAL);
    }
    Ok(mode)
}

pub(super) fn set_raw(saved: &Saved, mode: RawMode) -> io::Result<()> {
    let mut raw = *saved & !(ENABLE_LINE_INPUT | ENABLE_ECHO_INPUT | ENABLE_PROCESSED_INPUT);
    // The arrows and the like come as the escape sequences of the other systems
    raw |= ENABLE_VIRTUAL_TERMINAL_INPUT;
    if !mode.ctrl_c_as_byte {
        raw |= ENABLE_PROCESSED_INPUT;
    }
    set(raw)
}

pub(super) fn restore(saved: &Saved) {
    let _ = set(*saved);
}

fn set(mode: CONSOLE_MODE) -> io::Result<()> {
    // SAFETY: a plain call.
    if unsafe { SetConsoleMode(stdin(), mode) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// A console has no jobs in the background.
pub(super) fn may_change() -> bool {
    true
}

/// What was read of the console in raw mode and not given yet.
struct Pending {
    /// The first half of a surrogate pair at the end of a read
    high: Option<u16>,
    bytes: VecDeque<u8>,
}

static PENDING: Mutex<Pending> = Mutex::new(Pending {
    high: None,
    bytes: VecDeque::new(),
});

/// The most UTF-16 units asked of the console at a time.
const UNITS: usize = 1024;

/// Reads the keys typed at the console in raw mode into `buf`, waiting for the first; `None`
/// when the terminal is not in raw mode and nothing read in it is left.
pub(crate) fn read_raw(buf: &mut [u8]) -> Option<io::Result<usize>> {
    let mut pending = super::lock(&PENDING);
    while pending.bytes.is_empty() {
        // Asked again after a read that gave nothing: another task may have left raw mode
        if !super::is_raw() {
            pending.high = None;
            return None;
        }
        let mut units = [0u16; UNITS];
        let mut count = 0;
        // SAFETY: the buffer holds `UNITS` units, and the call writes how many it filled.
        let done = unsafe {
            ReadConsoleW(
                stdin(),
                units.as_mut_ptr().cast(),
                UNITS as u32,
                &mut count,
                std::ptr::null(),
            )
        };
        if done == 0 {
            return Some(Err(io::Error::last_os_error()));
        }
        // None came: Ctrl+C ended the read, and is handled as a signal
        pending.receive(&units[..count as usize]);
    }
    let count = buf.len().min(pending.bytes.len());
    for (to, byte) in buf.iter_mut().zip(pending.bytes.drain(..count)) {
        *to = byte;
    }
    Some(Ok(count))
}

impl Pending {
    /// Adds `units` as UTF-8 (an unpaired surrogate as U+FFFD), keeping a first half at the end
    /// for the next read.
    fn receive(&mut self, units: &[u16]) {
        let mut units: Vec<u16> = self
            .high
            .take()
            .into_iter()
            .chain(units.iter().copied())
            .collect();
        if units
            .last()
            .is_some_and(|unit| (0xD800..0xDC00).contains(unit))
        {
            self.high = units.pop();
        }
        for c in char::decode_utf16(units) {
            let c = c.unwrap_or(char::REPLACEMENT_CHARACTER);
            self.bytes.extend(c.encode_utf8(&mut [0; 4]).bytes());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // A surrogate pair split between two reads is one character, and an unpaired half is U+FFFD.
    #[test]
    fn joins_a_pair_split_between_reads() {
        let mut pending = Pending {
            high: None,
            bytes: VecDeque::new(),
        };
        pending.receive(&[0x61, 0xD83D]);
        assert_eq!(pending.bytes, b"a");
        pending.receive(&[0xDE00, 0xDC00]);
        assert_eq!(pending.bytes, "a\u{1F600}\u{FFFD}".as_bytes());
    }
}
