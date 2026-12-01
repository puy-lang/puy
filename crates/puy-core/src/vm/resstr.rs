//! The reads of `resourcestring`s (`ResStr`; `docs/spec/semantics.md` 3.6,
//! `docs/spec/bytecode.md` 2.1, `docs/design/i18n.md` 3.2 and chapter 9).
//!
//! A read gives the text of the current language, or the original text, a string constant of
//! the module made on first use like the one `LoadConst` loads. The translations are not loaded
//! yet (`Puy.Translations`), so the table of the language in use stays empty and every read is
//! the original.

use super::{Isolate, RefError, Slot};

/// The module's resource strings resolved for the language in use (`docs/design/i18n.md` 9).
#[derive(Debug, Default)]
pub(super) struct ResStrs {
    /// The translated text of each entry of the resource string section, a string this table
    /// holds a reference of (0 for none: the original is read). `None` while no language with
    /// translations is in use. Whatever fills it must also let go of those references when the
    /// language changes and when the isolate ends.
    current: Option<Box<[Slot]>>,
}

impl ResStrs {
    /// The translated text of entry `i` of the resource string section, if there is one.
    fn translated(&self, i: usize) -> Option<Slot> {
        let v = *self.current.as_ref()?.get(i)?;
        (v != 0).then_some(v)
    }
}

impl Isolate {
    /// The constant of the original text of entry `i` of the resource string section, when the
    /// read of the entry gives it (no translation).
    pub(super) fn res_str_original(&self, i: usize) -> Option<usize> {
        if self.res_strs.translated(i).is_some() {
            return None;
        }
        Some(self.module.res_strs[i].text as usize)
    }

    /// `ResStr A Bx`: `rA :=` the text of entry `Bx` (counted; the old `rA` is let go of).
    /// `Ok(false)` when the original text is a constant not made yet (`step` makes it, as for
    /// `LoadConst`).
    pub(super) fn op_res_str(&mut self, ra: usize, i: usize) -> Result<bool, RefError> {
        match self.res_strs.translated(i) {
            Some(v) => {
                self.put_shared(ra, v)?;
                Ok(true)
            }
            None => self.op_load_cached_const(ra, self.module.res_strs[i].text as usize),
        }
    }
}
