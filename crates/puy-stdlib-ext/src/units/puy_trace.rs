//! The unit `Puy.Trace.Native`, with which the Pascal units of the standard library write records to
//! the trace of the program (`docs/spec/trace.md` 5).

#[puy_ext::pascal_module(unit = "Puy.Trace.Native")]
pub mod native {
    use puy_ext::prelude::*;
    use puy_ext::{LogFields, TraceKind, TraceRecord};

    fn kind_of(name: &str) -> Result<TraceKind, PasError> {
        TraceKind::from_name(name)
            .ok_or_else(|| PasError::argument(format!("`{name}` is not a kind of the trace")))
    }

    /// Whether the records of `Kind` (`template`) are written: ask before making one.
    #[pascal_function]
    pub fn trace_enabled(ctx: &mut CallCtx<'_>, kind: &str) -> Result<bool, PasError> {
        let kind = kind_of(kind)?;
        Ok(ctx.trace_enabled(kind))
    }

    /// Writes a record about `Line` and `Column` (from 1; 0: not known) of `FileName` (empty:
    /// about no file), with each of `Values` under the key of `Keys` in its place. Nothing when
    /// the records of `Kind` are not written.
    #[pascal_function]
    #[allow(clippy::too_many_arguments)]
    pub fn write_trace(
        ctx: &mut CallCtx<'_>,
        kind: &str,
        message: &str,
        file_name: &str,
        line: i32,
        column: i32,
        keys: Vec<String>,
        values: Vec<String>,
    ) -> Result<(), PasError> {
        let kind = kind_of(kind)?;
        if keys.len() != values.len() {
            return Err(PasError::argument("a value for each key is needed"));
        }
        let fields = std::iter::zip(keys, values)
            .fold(LogFields::new(), |fields, (key, value)| fields.field(key, value));
        ctx.trace(TraceRecord {
            kind,
            message: message.into(),
            file: file_name.into(),
            line: line.try_into().unwrap_or(0),
            column: column.try_into().unwrap_or(0),
            fields,
        });
        Ok(())
    }
}
