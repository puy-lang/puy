//! The fatal diagnostics a runtime writes without a source position and without allocating: F0001
//! of the panic hook and F0003 of a refused allocation inside Rust (`docs/spec/diagnostics.md`
//! 4.9, `docs/design/host-interface.md` 3.8). The one place their text is made, shared by the
//! native runtime (standard error) and the browser runtime (the glue's `puy_fatal`).

use super::json::{write_json_escaped, write_json_string};

/// Writes a fatal diagnostic as one line in the text form, or in the JSON form of `--format
/// json` when `json`, without allocating.
pub fn write_fatal(
    w: &mut impl std::fmt::Write,
    code: &str,
    message: &str,
    json: bool,
) -> std::fmt::Result {
    if !json {
        return writeln!(w, "fatal[{code}]: {message}");
    }
    write!(
        w,
        "{{\"schema\":\"puy.diagnostics/1\",\"diagnostics\":[{{\"code\":\"{code}\",\"severity\":\"fatal\",\"name\":null,\"message\":"
    )?;
    write_json_string(w, message)?;
    write!(
        w,
        ",\"primary\":null,\"secondary\":[],\"notes\":[],\"fixes\":[],\"rendered\":\"fatal[{code}]: "
    )?;
    write_json_escaped(w, message)?;
    w.write_str("\"}],\"summary\":{\"errors\":1,\"warnings\":0,\"notes\":0}}\n")
}

/// A fixed buffer on the stack, for the text of a fatal diagnostic made where nothing may be
/// allocated (the allocator reporting its own failure). Text past its end is cut.
pub struct StackText {
    buf: [u8; 512],
    len: usize,
}

impl StackText {
    pub const fn new() -> StackText {
        StackText {
            buf: [0; 512],
            len: 0,
        }
    }

    /// The bytes written so far.
    pub fn as_bytes(&self) -> &[u8] {
        &self.buf[..self.len]
    }

    /// The text written so far, up to the last whole character when the end cut one.
    pub fn as_str(&self) -> &str {
        match std::str::from_utf8(self.as_bytes()) {
            Ok(s) => s,
            // `valid_up_to` ends on a character boundary
            Err(e) => std::str::from_utf8(&self.buf[..e.valid_up_to()]).unwrap_or_default(),
        }
    }
}

impl Default for StackText {
    fn default() -> Self {
        StackText::new()
    }
}

impl std::fmt::Write for StackText {
    fn write_str(&mut self, s: &str) -> std::fmt::Result {
        let n = s.len().min(self.buf.len() - self.len);
        self.buf[self.len..self.len + n].copy_from_slice(&s.as_bytes()[..n]);
        self.len += n;
        Ok(())
    }
}

/// The F0003 diagnostic for an allocation of `size` bytes inside Rust that was refused, in a
/// buffer on the stack: `out of memory: allocation of N bytes failed` once a program runs
/// (`running`), else `out of memory while compiling`.
pub fn out_of_memory(size: usize, running: bool, json: bool) -> StackText {
    let mut message = StackText::new();
    let _ = if running {
        std::fmt::Write::write_fmt(
            &mut message,
            format_args!("out of memory: allocation of {size} bytes failed"),
        )
    } else {
        std::fmt::Write::write_str(&mut message, "out of memory while compiling")
    };
    let mut text = StackText::new();
    let _ = write_fatal(&mut text, "F0003", message.as_str(), json);
    text
}

/// The message of the F0001 of a panic (`internal error: <payload> (<file>:<line>)`).
pub fn panic_message(info: &std::panic::PanicHookInfo<'_>) -> String {
    let msg = match info.payload().downcast_ref::<&str>() {
        Some(s) => (*s).to_string(),
        None => match info.payload().downcast_ref::<String>() {
            Some(s) => s.clone(),
            None => "panic".to_string(),
        },
    };
    let location = info
        .location()
        .map(|l| format!(" ({}:{})", l.file(), l.line()))
        .unwrap_or_default();
    format!("internal error: {msg}{location}")
}

#[cfg(test)]
mod tests {
    use super::*;

    // F0003 says which stage ran out: the size of the refused allocation once a program runs,
    // `while compiling` before.
    #[test]
    fn out_of_memory_names_the_stage() {
        assert_eq!(
            out_of_memory(4096, true, false).as_str(),
            "fatal[F0003]: out of memory: allocation of 4096 bytes failed\n"
        );
        assert_eq!(
            out_of_memory(4096, false, false).as_str(),
            "fatal[F0003]: out of memory while compiling\n"
        );
    }

    // Text past the end of the buffer is cut at a character boundary, not left as a broken
    // UTF-8 sequence.
    #[test]
    fn stack_text_cuts_at_a_character() {
        let mut t = StackText::new();
        let long = "あ".repeat(200); // 600 bytes
        let _ = std::fmt::Write::write_str(&mut t, &long);
        assert_eq!(t.as_bytes().len(), 512);
        assert_eq!(t.as_str(), "あ".repeat(170));
    }
}
