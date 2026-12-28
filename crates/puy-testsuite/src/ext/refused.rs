//! The unit `TestExt.Refused`: functions whose arguments are copied or converted for the call, by
//! the way each is, for the test of a system without memory for them (`tests/refused_argument.rs`).
//! Compiled into the test runtime (`puy-testsuite`), and into the shared library of
//! `puy-test-extension`.

#[puy_ext::pascal_module(unit = "TestExt.Refused")]
pub mod test_ext_refused {
    use puy_ext::prelude::*;

    #[pascal_function]
    pub fn bytes_with_context(_ctx: &mut CallCtx<'_>, data: &[u8]) -> i64 {
        data.len() as i64
    }

    #[pascal_function]
    pub async fn bytes_in_async(data: &[u8]) -> i64 {
        data.len() as i64
    }

    #[pascal_function]
    pub fn bytes_owned(data: Vec<u8>) -> i64 {
        data.len() as i64
    }

    /// Converted only when the string is not one byte per character.
    #[pascal_function]
    pub fn str_borrowed(text: &str) -> i64 {
        text.len() as i64
    }

    #[pascal_function]
    pub fn str_with_context(_ctx: &mut CallCtx<'_>, text: &str) -> i64 {
        text.len() as i64
    }

    #[pascal_function]
    pub async fn str_in_async(text: &str) -> i64 {
        text.len() as i64
    }

    #[pascal_function]
    pub fn str_owned(text: String) -> i64 {
        text.len() as i64
    }

    #[pascal_function]
    pub fn utf8_string_owned(text: Utf8String) -> i64 {
        text.0.len() as i64
    }

    #[pascal_function]
    pub fn utf8_string_with_context(_ctx: &mut CallCtx<'_>, text: Utf8String) -> i64 {
        text.0.len() as i64
    }

    #[pascal_function]
    pub fn pas_str_with_context(_ctx: &mut CallCtx<'_>, text: PasStr<'_>) -> i64 {
        text.len() as i64
    }

    #[pascal_function]
    pub async fn pas_str_in_async(text: PasStr<'_>) -> i64 {
        text.len() as i64
    }

    #[pascal_function]
    pub fn pas_string_owned(text: PasString) -> i64 {
        text.as_pas_str().len() as i64
    }

    #[pascal_function]
    pub fn integers_with_context(_ctx: &mut CallCtx<'_>, a: &[i32]) -> i64 {
        a.len() as i64
    }

    #[pascal_function]
    pub fn cardinals_with_context(_ctx: &mut CallCtx<'_>, a: &[u32]) -> i64 {
        a.len() as i64
    }

    #[pascal_function]
    pub fn int64s_with_context(_ctx: &mut CallCtx<'_>, a: &[i64]) -> i64 {
        a.len() as i64
    }

    #[pascal_function]
    pub fn singles_with_context(_ctx: &mut CallCtx<'_>, a: &[f32]) -> i64 {
        a.len() as i64
    }

    #[pascal_function]
    pub fn doubles_with_context(_ctx: &mut CallCtx<'_>, a: &[f64]) -> i64 {
        a.len() as i64
    }

    /// A record, read through its value.
    #[pascal_record(name = "TNote")]
    pub struct Note {
        text: String,
        tag: Utf8String,
        data: Vec<u8>,
    }

    #[pascal_function]
    pub fn note_size(note: Note) -> i64 {
        (note.text.len() + note.tag.0.len() + note.data.len()) as i64
    }

    #[pascal_function]
    pub fn strings_size(a: Vec<String>) -> i64 {
        a.iter().map(|s| s.len() as i64).sum()
    }

    #[pascal_function]
    pub fn strings_size_with_context(_ctx: &mut CallCtx<'_>, a: &[PasString]) -> i64 {
        a.iter().map(|s| s.as_pas_str().len() as i64).sum()
    }

    /// The rows, which a shared library is given as a whole.
    #[pascal_function]
    pub fn rows_size(rows: Vec<Vec<f64>>) -> i64 {
        rows.iter().map(|row| row.len() as i64).sum()
    }

    /// A string converted to the form of a `string` after it was copied.
    #[pascal_function]
    pub fn utf8_strings_size(a: Vec<Utf8String>) -> i64 {
        a.iter().map(|s| s.0.len() as i64).sum()
    }

    #[pascal_callback(name = "TTextFunc")]
    pub type TextFunc = fn() -> String;

    /// The length of what `f` returns, copied from the runtime by a shared library alone; -1 when
    /// that is refused as `EOutOfMemory`, which the function gets.
    #[pascal_function]
    pub fn called_size(ctx: &mut CallCtx<'_>, f: PasFn<TextFunc>) -> Result<i64, PasError> {
        match ctx.call(&f, Vec::new()) {
            Ok(Value::PasString(text)) => Ok(text.as_pas_str().len() as i64),
            Ok(_) => Err(PasError::argument("not a string")),
            Err(PasError::Raise { class, .. }) if class == "EOutOfMemory" => Ok(-1),
            Err(e) => Err(e),
        }
    }

    #[pascal_function]
    pub fn flags_set(a: Vec<bool>) -> i64 {
        a.iter().map(|&b| i64::from(b)).sum()
    }
}
