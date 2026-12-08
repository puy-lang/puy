//! The merge of `puy i18n update` (`docs/spec/i18n.md` 3): the template's entries with the
//! translations of a catalog, like gettext's `msgmerge` without guessing from similar texts.

use std::collections::HashMap;

use puy_po::{Catalog, Comment, Entry, quote};

use super::{FORMAT_FLAG, is_header};

/// The merged catalog of one translation and what changed.
pub(super) struct Merged {
    pub entries: Vec<Entry>,
    pub obsolete: Vec<Entry>,
    /// Template entries no translation was found for.
    pub new: usize,
    /// Entries given the translation of another entry, marked fuzzy.
    pub fuzzy: usize,
    /// Entries that became obsolete.
    pub obsolete_count: usize,
}

/// Where a template entry takes its translation from.
#[derive(Clone, Copy)]
enum From {
    /// An entry of the catalog (`obsolete` for a `#~` one).
    Entry {
        obsolete: bool,
        index: usize,
    },
    New,
}

/// Merges `template` into `catalog`:
///
/// 1. A template entry takes the translation of the entry with the same context and message ID
///    (the obsolete ones too): unchanged, unless the plural text changed (then fuzzy).
/// 2. The other template entries take, in order, the translation of a translated entry not
///    taken yet with the same context and another message ID, or with the same message ID (and
///    plural text) and another context, first among the entries, then the obsolete ones. Such an
///    entry is marked fuzzy, with the context and texts that changed as previous (`#|`).
/// 3. The translated entries no template entry took become obsolete (`#~`), before the obsolete
///    entries the catalog had; the untranslated ones are dropped.
pub(super) fn merge(template: &Catalog, catalog: &Catalog) -> Merged {
    let nplurals = catalog.header().nplurals();
    let old = catalog.entries();
    let old_obsolete = catalog.obsolete();
    let list = |obsolete: bool| if obsolete { old_obsolete } else { old };
    let indexes = [Index::new(old), Index::new(old_obsolete)];
    let mut taken = [vec![false; old.len()], vec![false; old_obsolete.len()]];
    let wanted: Vec<&Entry> = template
        .entries()
        .iter()
        .filter(|e| !is_header(e))
        .collect();
    let mut from = vec![From::New; wanted.len()];
    // Takes the first entry of `candidates` (indices of the entries, or of the obsolete ones)
    // not taken yet that `rule` accepts
    let mut take =
        |obsolete: bool, candidates: Option<&Vec<usize>>, rule: &dyn Fn(&Entry) -> bool| {
            let taken = &mut taken[usize::from(obsolete)];
            let index = candidates?
                .iter()
                .copied()
                .find(|&i| !taken[i] && rule(&list(obsolete)[i]))?;
            taken[index] = true;
            Some(From::Entry { obsolete, index })
        };
    // 1. The same key
    for (k, t) in wanted.iter().enumerate() {
        let key = (t.context.as_deref(), t.msgid.as_str());
        for obsolete in [false, true] {
            if let Some(f) = take(
                obsolete,
                indexes[usize::from(obsolete)].keys.get(&key),
                &|_| true,
            ) {
                from[k] = f;
                break;
            }
        }
    }
    // 2. The same context or the same text, among the translated entries
    for (k, t) in wanted.iter().enumerate() {
        if !matches!(from[k], From::New) {
            continue;
        }
        let same_context = |e: &Entry| has_translation(e) && e.msgid != t.msgid;
        let same_text = |e: &Entry| {
            has_translation(e) && e.msgid_plural == t.msgid_plural && e.context != t.context
        };
        'search: for by_context in [true, false] {
            for obsolete in [false, true] {
                let index = &indexes[usize::from(obsolete)];
                let found = if by_context {
                    let Some(c) = t.context.as_deref() else {
                        continue;
                    };
                    take(obsolete, index.contexts.get(c), &same_context)
                } else {
                    take(obsolete, index.texts.get(t.msgid.as_str()), &same_text)
                };
                if let Some(f) = found {
                    from[k] = f;
                    break 'search;
                }
            }
        }
    }
    let taken_obsolete = taken[1].clone();
    let taken = taken[0].clone();
    let mut merged = Merged {
        entries: Vec::new(),
        obsolete: Vec::new(),
        new: 0,
        fuzzy: 0,
        obsolete_count: 0,
    };
    // The header of the catalog stays as it is
    if let Some(h) = old.iter().find(|e| is_header(e)) {
        merged.entries.push(h.clone());
    }
    for (t, f) in wanted.iter().zip(&from) {
        let entry = match *f {
            From::New => {
                merged.new += 1;
                fresh(t, Vec::new(), forms(t, nplurals), false)
            }
            From::Entry { obsolete, index } => {
                let o = &list(obsolete)[index];
                let changed = o.context != t.context
                    || o.msgid != t.msgid
                    || o.msgid_plural != t.msgid_plural;
                let mut kept: Vec<Comment> = o
                    .comments
                    .iter()
                    .filter(|c| matches!(c, Comment::Translator(_)))
                    .cloned()
                    .collect();
                let fuzzy = changed || o.is_fuzzy();
                if changed {
                    merged.fuzzy += 1;
                    kept.extend(previous(o, t));
                } else if o.is_fuzzy() {
                    // The previous texts of an entry still to be checked stay
                    kept.extend(
                        o.comments
                            .iter()
                            .filter(|c| matches!(c, Comment::Previous(_)))
                            .cloned(),
                    );
                }
                fresh(t, kept, translations(o, t, nplurals), fuzzy)
            }
        };
        merged.entries.push(entry);
    }
    for (i, e) in old.iter().enumerate() {
        // An entry with nothing translated is dropped, not kept as obsolete
        if !taken[i] && !is_header(e) && has_translation(e) {
            merged.obsolete_count += 1;
            merged.obsolete.push(retired(e));
        }
    }
    for (i, e) in old_obsolete.iter().enumerate() {
        if !taken_obsolete[i] {
            merged.obsolete.push(e.clone());
        }
    }
    merged
}

/// The entries of a catalog (or its obsolete entries) by key, by context and by message ID, as
/// indices in input order. The header is left out.
struct Index<'a> {
    keys: HashMap<(Option<&'a str>, &'a str), Vec<usize>>,
    contexts: HashMap<&'a str, Vec<usize>>,
    texts: HashMap<&'a str, Vec<usize>>,
}

impl<'a> Index<'a> {
    fn new(entries: &'a [Entry]) -> Self {
        let mut index = Index {
            keys: HashMap::new(),
            contexts: HashMap::new(),
            texts: HashMap::new(),
        };
        for (i, e) in entries.iter().enumerate().filter(|(_, e)| !is_header(e)) {
            index
                .keys
                .entry((e.context.as_deref(), &e.msgid))
                .or_default()
                .push(i);
            if let Some(c) = &e.context {
                index.contexts.entry(c).or_default().push(i);
            }
            index.texts.entry(&e.msgid).or_default().push(i);
        }
        index
    }
}

/// Whether some form of `e` is translated (not empty).
fn has_translation(e: &Entry) -> bool {
    e.translations
        .iter()
        .any(|f| f.as_deref().is_some_and(|f| !f.is_empty()))
}

/// The number of forms of an untranslated entry.
fn forms(t: &Entry, nplurals: usize) -> Vec<Option<String>> {
    let n = if t.msgid_plural.is_some() {
        nplurals
    } else {
        1
    };
    vec![Some(String::new()); n]
}

/// The translations of `o` for the template entry `t`: the forms as they are, or, when one of
/// them is plural and the other not, the first form (and empty other forms).
fn translations(o: &Entry, t: &Entry, nplurals: usize) -> Vec<Option<String>> {
    let first = || o.translations.first().cloned().flatten();
    match (o.msgid_plural.is_some(), t.msgid_plural.is_some()) {
        (true, true) | (false, false) => o
            .translations
            .iter()
            .map(|f| Some(f.clone().unwrap_or_default()))
            .collect(),
        (false, true) => {
            let mut forms = forms(t, nplurals);
            forms[0] = Some(first().unwrap_or_default());
            forms
        }
        (true, false) => vec![Some(first().unwrap_or_default())],
    }
}

/// The template entry `t` with the translator comments and previous texts `kept` and the
/// translations `forms`: the comments of the template (extracted comments and references), the
/// kept ones, then the flags (the template's, and `fuzzy`).
fn fresh(t: &Entry, kept: Vec<Comment>, forms: Vec<Option<String>>, fuzzy: bool) -> Entry {
    let mut comments: Vec<Comment> = kept
        .iter()
        .filter(|c| matches!(c, Comment::Translator(_)))
        .cloned()
        .collect();
    comments.extend(
        t.comments
            .iter()
            .filter(|c| matches!(c, Comment::Extracted(_) | Comment::Reference(_)))
            .cloned(),
    );
    let mut flags: Vec<String> = Vec::new();
    if fuzzy {
        flags.push("fuzzy".to_string());
    }
    for c in &t.comments {
        if let Comment::Flags(f) = c {
            flags.extend(f.iter().filter(|f| *f != "fuzzy").cloned());
        }
    }
    if !flags.is_empty() {
        comments.push(Comment::Flags(flags));
    }
    comments.extend(
        kept.into_iter()
            .filter(|c| matches!(c, Comment::Previous(_))),
    );
    Entry::new(
        t.context.clone(),
        t.msgid.clone(),
        t.msgid_plural.clone(),
        forms,
        comments,
    )
}

/// The previous texts (`#|`) of `o` that differ in `t`.
fn previous(o: &Entry, t: &Entry) -> Vec<Comment> {
    let mut out = Vec::new();
    if o.context != t.context
        && let Some(c) = &o.context
    {
        out.push(Comment::Previous(format!("msgctxt {}", quote(c))));
    }
    if o.msgid != t.msgid {
        out.push(Comment::Previous(format!("msgid {}", quote(&o.msgid))));
    }
    if o.msgid_plural != t.msgid_plural
        && let Some(p) = &o.msgid_plural
    {
        out.push(Comment::Previous(format!("msgid_plural {}", quote(p))));
    }
    out
}

/// An entry the template no longer has, as an obsolete entry: its translator comments, flags
/// (but the format flag, which the template gives) and previous texts stay.
fn retired(e: &Entry) -> Entry {
    let comments = e
        .comments
        .iter()
        .filter_map(|c| match c {
            Comment::Translator(_) | Comment::Previous(_) => Some(c.clone()),
            Comment::Flags(f) => {
                let f: Vec<String> = f.iter().filter(|f| *f != FORMAT_FLAG).cloned().collect();
                (!f.is_empty()).then_some(Comment::Flags(f))
            }
            Comment::Extracted(_) | Comment::Reference(_) => None,
        })
        .collect();
    Entry::new(
        e.context.clone(),
        e.msgid.clone(),
        e.msgid_plural.clone(),
        e.translations.clone(),
        comments,
    )
}
