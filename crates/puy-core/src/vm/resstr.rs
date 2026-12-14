//! The translations of an isolate (`docs/spec/stdlib/Puy.Translations/README.md`,
//! `docs/design/i18n.md` chapters 5 and 9) and the reads of `resourcestring`s (`ResStr`;
//! `docs/spec/semantics.md` 3.6, `docs/spec/bytecode.md` 2.1, 2.27).
//!
//! The isolate keeps the registered translations (a file not parsed yet, or a parsed catalog
//! shared between isolates) in two layers: the application's (`LoadFile` and the others, and the
//! translations of `[translations]` of the program's package) and one per dependency package (its
//! `[translations]`; `docs/design/packages.md` 2.8). It also keeps the default language; each
//! task keeps its own language, which the tasks it starts copy. A language in use is a
//! [`Choice`]: its tag and the catalogs it resolved to when it was chosen. A string of a
//! dependency package is looked up in the application's catalog, then in its package's. A read of a `resourcestring` gives the text of the running
//! task's language (or the default one), from a table of the module's resource strings resolved
//! once per catalog, or the original text, a string constant of the module made on first use like
//! the one `LoadConst` loads.
//!
//! The choices that resolve to the same catalogs share a [`Resolved`]: the table of the module's
//! resource strings translated by them. The isolate keeps each one while a choice holds it, so
//! that a table without a live choice is found by its count alone, without looking at the
//! language of every task.

use std::cell::RefCell;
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
    /// A translation among the files of a package (`[translations]`), parsed when its language
    /// is first chosen (the VM reads it).
    Resource {
        package: u32,
        name: String,
        /// The name of the package, for W0043.
        owner: Arc<str>,
    },
    Parsed(Arc<Catalog>),
    /// A translation of a dependency package that could not be read or parsed (W0043 was given):
    /// its strings keep their original texts.
    Failed,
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
/// translations when it was chosen.
pub(super) struct Choice {
    tag: String,
    /// The catalogs it resolved to and their table (none: no catalog, the original texts).
    resolved: Option<Rc<Resolved>>,
}

/// Catalogs that choices resolved to, shared by those choices, and the table of the module's
/// resource strings they translate, once a read resolved it.
struct Resolved {
    key: TableKey,
    /// The translated text of each entry of the resource string section. The table holds a
    /// reference to each string, and 0 means the original is read.
    table: RefCell<Option<Box<[Slot]>>>,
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
    /// The application's layer.
    registered: Vec<Registered>,
    /// The layer of each dependency package by its number (none at 0).
    packages: Vec<Vec<Registered>>,
    /// The translations of `[translations]` were registered (on the first `Tr…` intrinsic).
    auto_registered: bool,
    default: Option<Rc<Choice>>,
    /// The language of each task that chose one or was started with one (kept here rather than
    /// in the task, so that a task costs nothing more without it).
    tasks: HashMap<TaskId, TaskLang, NumberHash>,
    /// The catalogs the choices resolved to, each once (a choice holds a reference to its own).
    /// Registration or selection releases those that no choice holds any longer (their count is
    /// 1, this one), with their tables. The remaining tables are released when the isolate
    /// finishes.
    resolved: Vec<Rc<Resolved>>,
}

/// The catalogs a table of resource strings is resolved with: the application's, and each
/// dependency package's (by its number; none at 0, the program's package).
#[derive(Clone)]
struct TableKey {
    catalog: Option<Arc<Catalog>>,
    packages: Box<[Option<Arc<Catalog>>]>,
}

/// Whether two catalogs are the same one.
fn same_catalog(a: &Option<Arc<Catalog>>, b: &Option<Arc<Catalog>>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => Arc::ptr_eq(a, b),
        (None, None) => true,
        _ => false,
    }
}

impl TableKey {
    /// Whether the two are the same catalogs.
    fn same(&self, other: &TableKey) -> bool {
        same_catalog(&self.catalog, &other.catalog)
            && self.packages.len() == other.packages.len()
            && self
                .packages
                .iter()
                .zip(&other.packages)
                .all(|(a, b)| same_catalog(a, b))
    }

    /// Whether it is no catalog (the original texts are read).
    fn is_original(&self) -> bool {
        self.catalog.is_none() && self.packages.iter().all(Option::is_none)
    }
}

/// What a new isolate starts with (`docs/spec/stdlib/Puy.Translations/README.md` 5): the
/// translations registered and the default language of the isolate that started it.
#[derive(Clone, Default)]
pub(super) struct TranslationSeed {
    registered: Vec<Registered>,
    packages: Vec<Vec<Registered>>,
    auto_registered: bool,
    default: Option<(String, Option<TableKey>)>,
}

/// The registration of `layer` that `tag` resolves to: the tag itself, then without its last
/// subtag, one at a time (`zh-Hant-TW`, `zh-Hant`, `zh`).
fn resolve_in(layer: &[Registered], tag: &str) -> Option<usize> {
    let mut key = tag_key(tag);
    loop {
        if key.is_empty() {
            return None;
        }
        if let Some(i) = layer.iter().position(|r| r.key == key) {
            return Some(i);
        }
        key.truncate(key.rfind('-')?);
    }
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
        self.resolved
            .iter()
            .filter(|r| r.table.borrow().is_some())
            .count()
    }

    /// The choice of `tag` that resolved to `key`: it shares the [`Resolved`] of the same
    /// catalogs, or adds one.
    fn make_choice(&mut self, tag: String, key: Option<TableKey>) -> Rc<Choice> {
        let resolved = key.filter(|k| !k.is_original()).map(|key| {
            match self.resolved.iter().find(|r| r.key.same(&key)) {
                Some(r) => Rc::clone(r),
                None => {
                    let r = Rc::new(Resolved {
                        key,
                        table: RefCell::new(None),
                    });
                    self.resolved.push(Rc::clone(&r));
                    r
                }
            }
        });
        Rc::new(Choice { tag, resolved })
    }

    /// The registered translation of the application's layer `tag` resolves to.
    fn resolve(&self, tag: &str) -> Option<usize> {
        resolve_in(&self.registered, tag)
    }

    /// The tag of the registration `tag` resolves to among those that `Languages`,
    /// `IsAvailable` and `Negotiate` see: the application's layer, or, when it has none, the
    /// layers of the dependency packages in the order of their numbers
    /// (`docs/spec/stdlib/Puy.Translations/README.md` 3.1).
    fn resolve_tag(&self, tag: &str) -> Option<&str> {
        if !self.registered.is_empty() {
            return self.resolve(tag).map(|i| self.registered[i].tag.as_str());
        }
        self.packages
            .iter()
            .find_map(|layer| resolve_in(layer, tag).map(|i| layer[i].tag.as_str()))
    }

    /// The tags `Languages` returns: the application's layer, or, when it has none, those of
    /// the layers of the dependency packages (each once, the first spelling).
    fn languages(&self) -> Vec<&str> {
        if !self.registered.is_empty() {
            return self.registered.iter().map(|r| r.tag.as_str()).collect();
        }
        let mut keys: Vec<&str> = Vec::new();
        let mut out = Vec::new();
        for r in self.packages.iter().flatten() {
            if !keys.contains(&r.key.as_str()) {
                keys.push(&r.key);
                out.push(r.tag.as_str());
            }
        }
        out
    }

    /// Registers `source` as the translation of `tag` in the application's layer (`package`
    /// 0) or that of a dependency package, in place of one registered for the same tag.
    fn register(&mut self, package: u32, tag: &str, source: Source) {
        let key = tag_key(tag);
        let r = Registered {
            tag: tag.to_owned(),
            key,
            source,
        };
        let layer = if package == 0 {
            &mut self.registered
        } else {
            let p = package as usize;
            if self.packages.len() <= p {
                self.packages.resize_with(p + 1, Vec::new);
            }
            &mut self.packages[p]
        };
        match layer.iter_mut().find(|x| x.key == r.key) {
            Some(x) => *x = r,
            None => layer.push(r),
        }
    }

    /// The choice of `tag` (none for `''`): the catalogs it resolves to now, if parsed.
    fn choice(&mut self, tag: &str) -> Option<Rc<Choice>> {
        if tag.is_empty() {
            return None;
        }
        let parsed = |layer: &[Registered]| {
            resolve_in(layer, tag).and_then(|i| match &layer[i].source {
                Source::Parsed(c) => Some(Arc::clone(c)),
                _ => None,
            })
        };
        let key = TableKey {
            catalog: parsed(&self.registered),
            packages: self.packages.iter().map(|l| parsed(l)).collect(),
        };
        Some(self.make_choice(tag.to_owned(), Some(key)))
    }

    /// What a new isolate starts with.
    pub(super) fn seed(&self) -> TranslationSeed {
        TranslationSeed {
            registered: self.registered.clone(),
            packages: self.packages.clone(),
            auto_registered: self.auto_registered,
            default: self
                .default
                .as_ref()
                .map(|c| (c.tag.clone(), c.resolved.as_ref().map(|r| r.key.clone()))),
        }
    }

    /// The translations of a new isolate.
    pub(super) fn from_seed(seed: TranslationSeed) -> ResStrs {
        let mut rs = ResStrs {
            registered: seed.registered,
            packages: seed.packages,
            auto_registered: seed.auto_registered,
            default: None,
            resolved: Vec::new(),
            tasks: HashMap::default(),
        };
        rs.default = seed.default.map(|(tag, key)| rs.make_choice(tag, key));
        rs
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
const INFO_LOAD: i64 = 5;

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

    /// The translated text of entry `i` of the resource string section in the running task's
    /// language, its table resolved on first use (0: the original text is read).
    fn res_str_translated(&mut self, i: usize) -> Result<Slot, RefError> {
        let Some(resolved) = self.current_choice().and_then(|c| c.resolved.as_ref()) else {
            return Ok(0);
        };
        if let Some(table) = &*resolved.table.borrow() {
            return Ok(table[i]);
        }
        let resolved = Rc::clone(resolved);
        let table = self.resolve_table(&resolved.key)?;
        let x = table[i];
        *resolved.table.borrow_mut() = Some(table);
        Ok(x)
    }

    /// The module's resource strings translated by the catalogs of `key`: the full name is the
    /// context, compared ignoring case, and the original text the `msgid`. A string of a
    /// dependency package is looked up in the application's catalog, then in its package's.
    fn resolve_table(&mut self, key: &TableKey) -> Result<Box<[Slot]>, RefError> {
        let found = key
            .catalog
            .as_deref()
            .map(contextual_translations)
            .unwrap_or_default();
        let package_found: Vec<HashMap<(String, &str), &str>> = key
            .packages
            .iter()
            .map(|c| {
                c.as_deref()
                    .map(contextual_translations)
                    .unwrap_or_default()
            })
            .collect();
        let module = Arc::clone(&self.module);
        // The package of each unit, by its name in lowercase
        let unit_packages: HashMap<String, u32> = if package_found.iter().any(|f| !f.is_empty()) {
            module
                .units
                .iter()
                .map(|u| (u.name.to_lowercase(), u.package))
                .collect()
        } else {
            HashMap::new()
        };
        let mut table = vec![0; module.res_strs.len()].into_boxed_slice();
        for (i, entry) in module.res_strs.iter().enumerate() {
            let original = match &module.consts[entry.text as usize] {
                ConstEntry::Str(s) => s.clone(),
                ConstEntry::Utf16(u) => String::from_utf16_lossy(u),
                _ => continue,
            };
            let name = entry.name.to_lowercase();
            let key = (name, original.as_str());
            let text = found.get(&key).or_else(|| {
                let unit = key.0.rsplit_once('.')?.0;
                let package = *unit_packages.get(unit)?;
                package_found.get(package as usize)?.get(&key)
            });
            let Some(text) = text else {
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

    /// Releases the resolved tables that no current or saved language choice can read: those
    /// of the catalogs that no choice holds any longer.
    fn release_unused_res_str_tables(&mut self) -> Result<(), BadRef> {
        let unused = self
            .res_strs
            .resolved
            .extract_if(.., |r| Rc::strong_count(r) == 1);
        for r in unused {
            if let Some(table) = r.table.take() {
                Self::release_table(&mut self.heap, &table)?;
            }
        }
        Ok(())
    }

    /// Lets go of the strings of the resolved tables (the end of the finishing stage).
    pub(super) fn release_res_strs(&mut self) -> Result<(), BadRef> {
        for r in std::mem::take(&mut self.res_strs.resolved) {
            if let Some(table) = r.table.take() {
                Self::release_table(&mut self.heap, &table)?;
            }
        }
        Ok(())
    }

    /// The constant of the original text of entry `i` of the resource string section, when the
    /// read of the entry gives it (no translation).
    pub(super) fn res_str_original(&mut self, i: usize) -> Result<Option<usize>, RefError> {
        if self.res_str_translated(i)? != 0 {
            return Ok(None);
        }
        Ok(Some(self.module.res_strs[i].text as usize))
    }

    /// `ResStr A Bx`: `rA :=` the text of entry `Bx` (counted; the old `rA` is let go of).
    /// `Ok(false)` when the original text is a constant not made yet (`step` makes it, as for
    /// `LoadConst`).
    pub(super) fn op_res_str(&mut self, ra: usize, i: usize) -> Result<bool, RefError> {
        let v = self.res_str_translated(i)?;
        if v != 0 {
            self.put_shared(ra, v)?;
            return Ok(true);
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
        self.res_strs.register(0, &lang, source);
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
            INFO_RESOLVE => rs.resolve_tag(&lang).unwrap_or_default().to_owned(),
            INFO_PATH => match rs.resolve(&lang).map(|i| &rs.registered[i].source) {
                Some(Source::File(p)) => p.clone(),
                _ => String::new(),
            },
            INFO_LANGUAGES => rs.languages().join("\n"),
            INFO_CURRENT => self
                .current_choice()
                .map_or(String::new(), |c| c.tag.clone()),
            INFO_DEFAULT => rs.default.as_ref().map_or(String::new(), |c| c.tag.clone()),
            INFO_LOAD => self.load_resources(&lang)?,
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
        let found = match self.current_choice().and_then(|c| c.resolved.clone()) {
            Some(resolved) => {
                let key = &resolved.key;
                let ctx = if has_ctx {
                    Some(self.tr_text(ctx)?)
                } else {
                    None
                };
                let s = self.tr_text(singular)?;
                let p = self.tr_text(plural)?;
                let lookup = |c: &Option<Arc<Catalog>>| {
                    c.as_ref()?
                        .lookup_plural(ctx.as_deref(), &s, &p, n)
                        .map(str::to_owned)
                };
                // The application's catalog, then that of the package of the caller of `TrN`
                lookup(&key.catalog).or_else(|| {
                    if key.packages.iter().all(Option::is_none) {
                        return None;
                    }
                    let package = self.caller_package();
                    lookup(key.packages.get(package as usize)?)
                })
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

    /// Registers the translations of the packages that write `[translations]`
    /// (`docs/spec/packages.md` 10.4), once per isolate (before any other registration): the
    /// files with the extension `.po` directly in the folder of each, the program's in the
    /// application's layer, a dependency package's in its own, by name.
    fn register_package_translations(&mut self) {
        if self.res_strs.auto_registered {
            return;
        }
        self.res_strs.auto_registered = true;
        let Some(resources) = self.resources() else {
            return;
        };
        for t in resources.translations() {
            let (package, dir) = (t.package, t.dir);
            let owner: Arc<str> = t.name.into();
            let Ok(names) = resources.list(package, &dir) else {
                continue;
            };
            for name in names {
                let Some(file) = name
                    .strip_prefix(dir.as_str())
                    .and_then(|r| r.strip_prefix('/'))
                    .filter(|f| !f.contains('/'))
                else {
                    continue;
                };
                let Some(tag) = file.strip_suffix(".po").filter(|t| !t.is_empty()) else {
                    continue;
                };
                let tag = tag.to_owned();
                let source = Source::Resource {
                    package,
                    name,
                    owner: Arc::clone(&owner),
                };
                self.res_strs.register(package, &tag, source);
            }
        }
    }

    /// The text of the translation `name` of `package`, or why it cannot be read: as
    /// `(line, column, message)` (0 and 0 when it cannot be read).
    fn read_translation(&self, package: u32, name: &str) -> Result<Catalog, (u32, u32, String)> {
        let Some(resources) = self.resources() else {
            return Err((0, 0, "file not found".into()));
        };
        let bytes = match resources.read(package, name) {
            Ok(Some(b)) => b,
            Ok(None) => return Err((0, 0, "file not found".into())),
            Err(e) => return Err((0, 0, e.fixed_text().to_string())),
        };
        // The byte order mark is skipped (the bytes are counted from the start of the file)
        let skipped = if bytes.starts_with(b"\xEF\xBB\xBF") {
            3
        } else {
            0
        };
        let text = std::str::from_utf8(&bytes[skipped..]).map_err(|e| {
            let at = skipped + e.valid_up_to();
            (0, 0, format!("invalid UTF-8 at byte {at}"))
        })?;
        Catalog::parse(text).map_err(|e| (e.line as u32, e.column as u32, e.kind.message().into()))
    }

    /// `TrInfo(5, Language)`: parses the translations among the files of the packages that
    /// `Language` resolves to and are not parsed yet. A dependency package's that cannot be
    /// read or parsed is W0043, and its strings keep their original texts; the result is the
    /// error of the application's (`name`, line, column and message on four lines; `''`: none),
    /// which is parsed again when the language is chosen next.
    fn load_resources(&mut self, tag: &str) -> Result<String, RefError> {
        if tag.is_empty() {
            return Ok(String::new());
        }
        for p in 1..self.res_strs.packages.len() {
            let Some(i) = resolve_in(&self.res_strs.packages[p], tag) else {
                continue;
            };
            let Source::Resource {
                package,
                name,
                owner,
            } = &self.res_strs.packages[p][i].source
            else {
                continue;
            };
            let (package, name, owner) = (*package, name.clone(), Arc::clone(owner));
            let source = match self.read_translation(package, &name) {
                Ok(c) => Source::Parsed(Arc::new(c)),
                Err((line, column, message)) => {
                    let place = if line == 0 {
                        name
                    } else {
                        format!("{name}:{line}:{column}")
                    };
                    self.warn_package_translation(&owner, &place, &message);
                    Source::Failed
                }
            };
            self.res_strs.packages[p][i].source = source;
        }
        let Some(i) = self.res_strs.resolve(tag) else {
            return Ok(String::new());
        };
        let Source::Resource { package, name, .. } = &self.res_strs.registered[i].source else {
            return Ok(String::new());
        };
        let (package, name) = (*package, name.clone());
        match self.read_translation(package, &name) {
            Ok(c) => {
                self.res_strs.registered[i].source = Source::Parsed(Arc::new(c));
                Ok(String::new())
            }
            Err((line, column, message)) => Ok(format!("{name}\n{line}\n{column}\n{message}")),
        }
    }

    /// Runs a `Tr…` intrinsic (`docs/spec/bytecode.md` 2.27).
    pub(super) fn op_translations(&mut self, id: u8, ra: usize, rb: usize) -> Step {
        use crate::bytecode::op::intr;
        self.register_package_translations();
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
