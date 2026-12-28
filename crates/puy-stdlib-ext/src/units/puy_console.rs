//! The Rust part of `Puy.Console`: the unit `Puy.Console.Native`, which the Pascal unit uses in
//! its `implementation` part (specification: `docs/spec/stdlib/Puy.Console/README.md` 5, 6). The
//! streams need none: they are intrinsics of the VM.

#[puy_ext::pascal_module(unit = "Puy.Console.Native")]
pub mod native {
    use puy_ext::prelude::*;
    use puy_ext::{Capability, Console, RawMode, StdStream};

    /// The console of the host, or the error of a host without one, naming `what`.
    fn console<'a>(
        ctx: &'a mut CallCtx<'_>,
        what: &str,
    ) -> Result<&'a mut dyn Console, PasError> {
        let host = ctx.host();
        let absent = host.absent.get(Capability::Console);
        match host.console.as_deref_mut() {
            Some(console) => Ok(console),
            None => Err(PasError::host(
                &absent.error(what),
                format!("not supported on this target: {what}"),
            )),
        }
    }

    /// Whether the standard stream `stream` (an ordinal of `TStandardStream`) is a terminal
    /// (`Console.is_terminal`); `False` without a console.
    #[pascal_function]
    pub fn stream_is_terminal(ctx: &mut CallCtx<'_>, stream: i32) -> bool {
        let stream = match stream {
            0 => StdStream::Input,
            1 => StdStream::Output,
            _ => StdStream::Error,
        };
        ctx.host()
            .console
            .as_deref_mut()
            .is_some_and(|console| console.is_terminal(stream))
    }

    #[pascal_record(name = "TNativeConsoleSize")]
    pub struct Size {
        pub columns: i32,
        pub rows: i32,
    }

    /// The size of the terminal (`Console.terminal_size`).
    #[pascal_function]
    pub fn terminal_size(ctx: &mut CallCtx<'_>) -> Result<Size, PasError> {
        let size = console(ctx, "Console.Size")?.terminal_size()?;
        Ok(Size {
            columns: size.columns.into(),
            rows: size.rows.into(),
        })
    }

    /// Enters a raw mode (`Console.enter_raw_mode`) and returns its number.
    #[pascal_function]
    pub fn enter_raw_mode(ctx: &mut CallCtx<'_>, ctrl_c_as_byte: bool) -> Result<i64, PasError> {
        let mode = RawMode { ctrl_c_as_byte };
        let id = console(ctx, "Console.RawMode")?.enter_raw_mode(mode)?;
        Ok(id as i64)
    }

    /// Leaves the raw mode `id` (`Console.leave_raw_mode`).
    #[pascal_function]
    pub fn leave_raw_mode(ctx: &mut CallCtx<'_>, id: i64) {
        if let Some(console) = ctx.host().console.as_deref_mut() {
            console.leave_raw_mode(id as u64);
        }
    }
}
