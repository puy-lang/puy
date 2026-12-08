//! The translations of an isolate (`docs/spec/stdlib/Puy.Translations/README.md`,
//! `docs/design/i18n.md` chapters 5 and 9) and the reads of `resourcestring`s (`ResStr`;
//! `docs/spec/semantics.md` 3.6, `docs/spec/bytecode.md` 2.1, 2.27).
//!
//! The isolate keeps the registered translations (a file not parsed yet, or a parsed catalog
//! shared between isolates) and the default language; each task keeps its own language, which
//! the tasks it starts copy. A language in use is a [`Choice`]: its tag and the catalog it
//! resolved to when it was chosen. A read of a `resourcestring` gives the text of the running
//! task's language (or the default one), from a table of the module's resource strings resolved
//! once per catalog, or the original text, a string constant of the module made on first use like
//! the one `LoadConst` loads.

use std::cell::Cell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use puy_po::Catalog;

use super::heap::{BadRef, Heap, OutOfMemory, PStr};
use super::task::{NumberHash, TaskId};
use super::{Isolate, RefError, Slot, Step, oom};
use crate::bytecode::ConstEntry;

/// Where a registered translation comes from.
#[derive(Clone)]
enum Source {
    /// A file registered by `LoadFile` / `LoadDirectory`, parsed when its language is first
    /// chosen (`Puy.Translations` reads it).
    File(String),
    Parsed(Arc<Catalog>),
}

/// A registered translation.
#[derive(Clone)]
struct Registered {
    /// The tag as registered.
    tag: String,
    /// The tag compared ([`tag_key`]).
    key: String,
    source: Source,
}

/// A language chosen for the isolate or for a task: what it resolved to among the registered
/// translations when it was chosen (none: the original texts).
pub(super) struct Choice {
    tag: String,
    catalog: Option<Arc<Catalog>>,
    /// The index of the catalog's table in [`ResStrs::tables`], once a read resolved it.
    table: Cell<Option<usize>>,
}

/// The language of a task.
#[derive(Default)]
struct TaskLang {
    /// `None`: the isolate's default.
    current: Option<Rc<Choice>>,
    /// The languages `TrSelect` replaced, restored by their tokens (their positions).
    saved: Vec<Option<Rc<Choice>>>,
}

/// The translations of an isolate.
#[derive(Default)]
pub(super) struct ResStrs {
    registered: Vec<Registered>,
    default: Option<Rc<Choice>>,
    /// The language of each task that chose one or was started with one (kept here rather than
    /// in the task, so that a task costs nothing more without it).
    tasks: HashMap<TaskId, TaskLang, NumberHash>,
    /// The resource strings of the module resolved for a catalog: the translated text of each
    /// entry of the resource string section. The table holds a reference to each string, and
    /// 0 means the original is read. Registration or selection releases tables without a live
    /// choice. The remaining tables are released when the isolate finishes.
    tables: Vec<(Arc<Catalog>, Box<[Slot]>)>,
}

/// What a new isolate starts with (`docs/spec/stdlib/Puy.Translations/README.md` 5): the
/// translations registered and the default language of the isolate that started it.
#[derive(Clone, Default)]
pub(super) struct TranslationSeed {
    registered: Vec<Registered>,
    default: Option<(String, Option<Arc<Catalog>>)>,
}

/// The tag compared: `_` as `-`, ASCII letters in lowercase.
fn tag_key(tag: &str) -> String {
    tag.chars()
        .map(|c| {
            if c == '_' {
                '-'
            } else {
                c.to_ascii_lowercase()
            }
        })
        .collect()
}

impl ResStrs {
    #[cfg(test)]
    pub(super) fn table_count(&self) -> usize {
        self.tables.len()
    }

    /// The registered translation `tag` resolves to: the tag itself, then without its last
    /// subtag, one at a time (`zh-Hant-TW`, `zh-Hant`, `zh`).
    fn resolve(&self, tag: &str) -> Option<usize> {
        let mut key = tag_key(tag);
        loop {
            if key.is_empty() {
                return None;
            }
            if let Some(i) = self.registered.iter().position(|r| r.key == key) {
                return Some(i);
            }
            key.truncate(key.rfind('-')?);
        }
    }

    /// Registers `source` as the translation of `tag`, in place of one registered for the same
    /// tag.
    fn register(&mut self, tag: &str, source: Source) {
        let key = tag_key(tag);
        let r = Registered {
            tag: tag.to_owned(),
            key,
            source,
        };
        match self.registered.iter_mut().find(|x| x.key == r.key) {
            Some(x) => *x = r,
            None => self.registered.push(r),
        }
    }

    /// The choice of `tag` (none for `''`): the catalog it resolves to now, if parsed.
    fn choice(&self, tag: &str) -> Option<Rc<Choice>> {
        if tag.is_empty() {
            return None;
        }
        let catalog = self
            .resolve(tag)
            .and_then(|i| match &self.registered[i].source {
                Source::Parsed(c) => Some(Arc::clone(c)),
                Source::File(_) => None,
            });
        Some(Rc::new(Choice {
            tag: tag.to_owned(),
            catalog,
            table: Cell::new(None),
        }))
    }

    /// What a new isolate starts with.
    pub(super) fn seed(&self) -> TranslationSeed {
        TranslationSeed {
            registered: self.registered.clone(),
            default: self
                .default
                .as_ref()
                .map(|c| (c.tag.clone(), c.catalog.clone())),
        }
    }

    /// The translations of a new isolate.
    pub(super) fn from_seed(seed: TranslationSeed) -> ResStrs {
        ResStrs {
            registered: seed.registered,
            default: seed.default.map(|(tag, catalog)| {
                Rc::new(Choice {
                    tag,
                    catalog,
                    table: Cell::new(None),
                })
            }),
            tables: Vec::new(),
            tasks: HashMap::default(),
        }
    }

    /// The task `child` started by `parent` starts with its language.
    pub(super) fn task_started(&mut self, parent: TaskId, child: TaskId) {
        if self.tasks.is_empty() {
            return;
        }
        if let Some(current) = self.tasks.get(&parent).and_then(|l| l.current.clone()) {
            self.tasks.insert(
                child,
                TaskLang {
                    current: Some(current),
                    saved: Vec::new(),
                },
            );
        }
    }

    /// The task `id` finished.
    pub(super) fn task_finished(&mut self, id: TaskId) {
        if !self.tasks.is_empty() {
            self.tasks.remove(&id);
        }
    }
}

/// The translation of each `(context in lowercase, msgid)` of a catalog that a `resourcestring`
/// can read: a singular message with a context, neither fuzzy nor empty.
fn contextual_translations(catalog: &Catalog) -> HashMap<(String, &str), &str> {
    let mut out = HashMap::new();
    for e in catalog.entries() {
        let Some(ctx) = &e.context else { continue };
        if e.msgid_plural.is_some() || e.is_fuzzy() {
            continue;
        }
        if let Some(Some(t)) = e.translations.first()
            && !t.is_empty()
        {
            out.insert((ctx.to_lowercase(), e.msgid.as_str()), t.as_str());
        }
    }
    out
}

/// `TrInfo` operations (`docs/spec/bytecode.md` 2.27).
const INFO_RESOLVE: i64 = 0;
const INFO_PATH: i64 = 1;
const INFO_LANGUAGES: i64 = 2;
const INFO_CURRENT: i64 = 3;
const INFO_DEFAULT: i64 = 4;

/// `TrSelect` operations (`docs/spec/bytecode.md` 2.27).
const SELECT_DEFAULT: i64 = 0;
const SELECT_TASK: i64 = 1;
const SELECT_RESTORE: i64 = 2;

impl Isolate {
    /// The language of the running task, or the isolate's default.
    fn current_choice(&self) -> Option<&Rc<Choice>> {
        let rs = &self.res_strs;
        if rs.tasks.is_empty() {
            return rs.default.as_ref();
        }
        rs.tasks
            .get(&self.sched.current)
            .and_then(|l| l.current.as_ref())
            .or(rs.default.as_ref())
    }

    /// The table of the running task's language, resolved on first use (`None`: the original
    /// texts are read).
    fn res_str_table(&mut self) -> Result<Option<usize>, RefError> {
        let Some(choice) = self.current_choice() else {
            return Ok(None);
        };
        if let Some(t) = choice.table.get() {
            return Ok(Some(t));
        }
        let Some(catalog) = choice.catalog.clone() else {
            return Ok(None);
        };
        let choice = Rc::clone(choice);
        let t = match self
            .res_strs
            .tables
            .iter()
            .position(|(c, _)| Arc::ptr_eq(c, &catalog))
        {
            Some(t) => t,
            None => {
                let table = self.resolve_table(&catalog)?;
                self.res_strs.tables.push((catalog, table));
                self.res_strs.tables.len() - 1
            }
        };
        choice.table.set(Some(t));
        Ok(Some(t))
    }

    /// The module's resource strings translated by `catalog`: the full name is the context,
    /// compared ignoring case, and the original text the `msgid`.
    fn resolve_table(&mut self, catalog: &Catalog) -> Result<Box<[Slot]>, RefError> {
        let found = contextual_translations(catalog);
        let module = Arc::clone(&self.module);
        let mut table = vec![0; module.res_strs.len()].into_boxed_slice();
        for (i, entry) in module.res_strs.iter().enumerate() {
            let original = match &module.consts[entry.text as usize] {
                ConstEntry::Str(s) => s.clone(),
                ConstEntry::Utf16(u) => String::from_utf16_lossy(u),
                _ => continue,
            };
            let Some(text) = found.get(&(entry.name.to_lowercase(), original.as_str())) else {
                continue;
            };
            let s = match PStr::from_text(text) {
                Ok(s) => s,
                Err(OutOfMemory) => {
                    Self::release_table(&mut self.heap, &table)?;
                    return Err(RefError::Rt(oom()));
                }
            };
            match self.alloc_string(s) {
                Ok(x) => table[i] = x,
                Err(e) => {
                    Self::release_table(&mut self.heap, &table)?;
                    return Err(RefError::Rt(e));
                }
            }
        }
        Ok(table)
    }

    fn release_table(heap: &mut Heap, table: &[Slot]) -> Result<(), BadRef> {
        for &x in table {
            heap.release(x)?;
        }
        Ok(())
    }

    /// Releases the resolved tables that no current or saved language choice can read.
    fn release_unused_res_str_tables(&mut self) -> Result<(), BadRef> {
        let rs = &mut self.res_strs;
        if rs.tables.is_empty() {
            return Ok(());
        }
        let choices = rs.default.iter().chain(
            rs.tasks
                .values()
                .flat_map(|lang| lang.current.iter().chain(lang.saved.iter().flatten())),
        );
        let mut unused = rs
            .tables
            .extract_if(.., |(catalog, _)| {
                !choices.clone().any(|choice| {
                    choice
                        .catalog
                        .as_ref()
                        .is_some_and(|selected| Arc::ptr_eq(catalog, selected))
                })
            })
            .peekable();
        if unused.peek().is_some() {
            // Removing a table can shift the indices cached by the remaining choices.
            for choice in choices.clone() {
                choice.table.set(None);
            }
            for (_, table) in unused {
                Self::release_table(&mut self.heap, &table)?;
            }
        }
        Ok(())
    }

    /// Lets go of the strings of the resolved tables (the end of the finishing stage).
    pub(super) fn release_res_strs(&mut self) -> Result<(), BadRef> {
        for (_, table) in std::mem::take(&mut self.res_strs.tables) {
            Self::release_table(&mut self.heap, &table)?;
        }
        Ok(())
    }

    /// The constant of the original text of entry `i` of the resource string section, when the
    /// read of the entry gives it (no translation).
    pub(super) fn res_str_original(&mut self, i: usize) -> Result<Option<usize>, RefError> {
        if let Some(t) = self.res_str_table()?
            && self.res_strs.tables[t].1[i] != 0
        {
            return Ok(None);
        }
        Ok(Some(self.module.res_strs[i].text as usize))
    }

    /// `ResStr A Bx`: `rA :=` the text of entry `Bx` (counted; the old `rA` is let go of).
    /// `Ok(false)` when the original text is a constant not made yet (`step` makes it, as for
    /// `LoadConst`).
    pub(super) fn op_res_str(&mut self, ra: usize, i: usize) -> Result<bool, RefError> {
        if let Some(t) = self.res_str_table()? {
            let v = self.res_strs.tables[t].1[i];
            if v != 0 {
                self.put_shared(ra, v)?;
                return Ok(true);
            }
        }
        self.op_load_cached_const(ra, self.module.res_strs[i].text as usize)
    }

    /// The text of the string `x`.
    fn tr_text(&self, x: Slot) -> Result<String, RefError> {
        Ok(self.heap.get(x)?.text())
    }

    /// `rA :=` a new string of `text`.
    fn tr_put_text(&mut self, ra: usize, text: &str) -> Result<(), RefError> {
        let s = PStr::from_text(text).map_err(|OutOfMemory| RefError::Rt(oom()))?;
        let x = self.alloc_string(s).map_err(RefError::Rt)?;
        Ok(self.put(ra, x)?)
    }

    /// `TrRegister(Language, Path, Text, Parse)` (`I214`): registers the file `Path` as the
    /// translation of `Language`, or with `Parse` the text `Text` parsed now. `rA :=` the error
    /// of the parse as `line:column: message` (`''`: none; nothing is registered then).
    pub(super) fn op_tr_register(&mut self, ra: usize, rb: usize) -> Result<(), RefError> {
        let regs = &self.task.regs;
        let (lang, path, text, parse) = (regs[rb], regs[rb + 1], regs[rb + 2], regs[rb + 3] != 0);
        let lang = self.tr_text(lang)?;
        let source = if parse {
            let text = self.tr_text(text)?;
            match Catalog::parse(&text) {
                Ok(c) => Source::Parsed(Arc::new(c)),
                Err(e) => return self.tr_put_text(ra, &e.to_string()),
            }
        } else {
            Source::File(self.tr_text(path)?)
        };
        self.res_strs.register(&lang, source);
        self.release_unused_res_str_tables()?;
        self.tr_put_text(ra, "")
    }

    /// `TrInfo(Op, Language)` (`I215`): `rA :=` a string about the translations
    /// (`docs/spec/bytecode.md` 2.27).
    pub(super) fn op_tr_info(&mut self, ra: usize, rb: usize) -> Result<(), RefError> {
        let (op, lang) = (self.task.regs[rb], self.task.regs[rb + 1]);
        let lang = self.tr_text(lang)?;
        let rs = &self.res_strs;
        let text = match op {
            INFO_RESOLVE => rs
                .resolve(&lang)
                .map_or(String::new(), |i| rs.registered[i].tag.clone()),
            INFO_PATH => match rs.resolve(&lang).map(|i| &rs.registered[i].source) {
                Some(Source::File(p)) => p.clone(),
                _ => String::new(),
            },
            INFO_LANGUAGES => rs
                .registered
                .iter()
                .map(|r| r.tag.as_str())
                .collect::<Vec<_>>()
                .join("\n"),
            INFO_CURRENT => self
                .current_choice()
                .map_or(String::new(), |c| c.tag.clone()),
            INFO_DEFAULT => rs.default.as_ref().map_or(String::new(), |c| c.tag.clone()),
            _ => {
                return Err(BadRef {
                    message: format!("`TrInfo` of operation {op}"),
                }
                .into());
            }
        };
        self.tr_put_text(ra, &text)
    }

    /// `TrSelect(Op, Language, Token)` (`I216`): chooses `Language` as the isolate's default
    /// language (`rA := 0`), or as the running task's (`rA :=` the token that restores the
    /// previous one), or restores the task's language of the token.
    pub(super) fn op_tr_select(&mut self, ra: usize, rb: usize) -> Result<(), RefError> {
        let regs = &self.task.regs;
        let (op, lang, token) = (regs[rb], regs[rb + 1], regs[rb + 2]);
        let result = match op {
            SELECT_DEFAULT => {
                let lang = self.tr_text(lang)?;
                self.res_strs.default = self.res_strs.choice(&lang);
                0
            }
            SELECT_TASK => {
                let lang = self.tr_text(lang)?;
                let choice = self.res_strs.choice(&lang);
                let lang = self.res_strs.tasks.entry(self.sched.current).or_default();
                let old = std::mem::replace(&mut lang.current, choice);
                lang.saved.push(old);
                lang.saved.len() as i64 - 1
            }
            SELECT_RESTORE => {
                let lang = self.res_strs.tasks.get_mut(&self.sched.current);
                let Some((lang, depth)) = lang.and_then(|l| {
                    let d = usize::try_from(token).ok().filter(|&d| d < l.saved.len())?;
                    Some((l, d))
                }) else {
                    return Err(BadRef {
                        message: format!("`TrSelect` restores token {token}"),
                    }
                    .into());
                };
                lang.current = lang.saved.drain(depth..).next().flatten();
                if lang.current.is_none() && lang.saved.is_empty() {
                    self.res_strs.tasks.remove(&self.sched.current);
                }
                0
            }
            _ => {
                return Err(BadRef {
                    message: format!("`TrSelect` of operation {op}"),
                }
                .into());
            }
        };
        self.task.regs[ra] = result;
        self.release_unused_res_str_tables()?;
        Ok(())
    }

    /// `TrPlural(Context, HasContext, Singular, Plural, N)` (`I217`): `rA :=` the form the
    /// catalog of the current language chooses for `N`, or the original (`Singular` for 1,
    /// `Plural` otherwise).
    pub(super) fn op_tr_plural(&mut self, ra: usize, rb: usize) -> Result<(), RefError> {
        let regs = &self.task.regs;
        let (ctx, has_ctx, singular, plural, n) = (
            regs[rb],
            regs[rb + 1] != 0,
            regs[rb + 2],
            regs[rb + 3],
            regs[rb + 4],
        );
        let catalog = self.current_choice().and_then(|c| c.catalog.clone());
        let found = match &catalog {
            Some(c) => {
                let ctx = if has_ctx {
                    Some(self.tr_text(ctx)?)
                } else {
                    None
                };
                let s = self.tr_text(singular)?;
                let p = self.tr_text(plural)?;
                c.lookup_plural(ctx.as_deref(), &s, &p, n)
                    .map(str::to_owned)
            }
            None => None,
        };
        match found {
            Some(t) => self.tr_put_text(ra, &t),
            None => {
                let x = if n == 1 { singular } else { plural };
                Ok(self.put_shared(ra, x)?)
            }
        }
    }

    /// Runs a `Tr…` intrinsic (`docs/spec/bytecode.md` 2.27).
    pub(super) fn op_translations(&mut self, id: u8, ra: usize, rb: usize) -> Step {
        use crate::bytecode::op::intr;
        let r = match id {
            intr::TR_REGISTER => self.op_tr_register(ra, rb),
            intr::TR_INFO => self.op_tr_info(ra, rb),
            intr::TR_SELECT => self.op_tr_select(ra, rb),
            _ => self.op_tr_plural(ra, rb),
        };
        match r {
            Ok(()) => Step::Continue,
            Err(e) => e.into_step(),
        }
    }
}
