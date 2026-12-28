//! The Pascal sources of the standard library units (`docs/spec/collections.md` 1.2).
//!
//! The sources are embedded compressed with Zstandard, each unit (its own file and those it
//! includes) on its own, and a unit is unpacked when its text is first read; this crate only maps
//! a unit name to its source and does no I/O, so it builds for `wasm32-wasip2` and
//! `wasm32-unknown-unknown` like `puy-core`.
//!
//! The documentation comments (`///`) are not in these sources: they are embedded on their own,
//! and [`Unit::documented_source`] puts them back for `puy doc`.
//!
//! A large unit is kept in one file per type: its own file names the others with `{$I}` lines,
//! which the build (`build.rs`) replaces with the pieces of the files that make up the source.
//! The table of units is made by the build from the files under `units/`. The files of a type
//! (a part) are read only when the program uses a name they declare, which the table lists.

use std::borrow::Cow;
use std::sync::OnceLock;

/// A unit of the standard library written in Pascal.
#[derive(Debug, Clone, Copy)]
pub struct Unit {
    /// The unit name as written in its heading (`System.Generics.Collections`).
    pub name: &'static str,
    /// The files of the unit: its own file first, then the files it includes in the order of
    /// the `{$I}` lines.
    pub files: &'static [File],
    /// The pieces of the files that make up the source, in order. Empty when the source is the
    /// whole of the first file (a unit that includes no file).
    pub pieces: &'static [Piece],
    /// The parts of the unit: the included files grouped by the name before their section
    /// (`System.SysUtils/TEncoding`), each read only when the program uses a name it declares
    /// (`docs/spec/collections.md` 1.2).
    pub parts: &'static [Part],
}

/// A part of a unit: the included files that share a name before the section
/// (`System.SysUtils/TEncoding.Interface.inc`, `….Implementation.inc`, `….Finalization.inc`),
/// read or left out together.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Part {
    /// The path of its files without the section and the extension (`System.SysUtils/TEncoding`).
    pub name: &'static str,
    /// The names declared at the top level of its files, lowercase: a file that writes one of
    /// them reads the part. A part that declares a helper also lists the type the helper is for
    /// and the distinct types declared from it (`TDateTime`, `TDate`, `TTime`).
    pub names: &'static [&'static str],
    /// The names of the other parts (of any unit) that its files write, lowercase: reading the
    /// part reads those too.
    pub refs: &'static [&'static str],
}

/// The members the part of `System` written in Pascal declares in a built-in helper.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HelperMembers {
    /// The name of the built-in helper (`TStringHelper`).
    pub helper: &'static str,
    /// The part of `System` that declares the helper (an index into its `parts`).
    pub part: u32,
    /// Its methods, properties and constants, in the order of their declarations.
    pub members: &'static [&'static str],
}

/// The parts of `System` a part of the standard library (or a unit's own file) uses: a
/// member of a built-in helper or a name `System` declares that some of its code asks for. The
/// compiler reads them with the part, so that the analysis need not run again to read them
/// (`docs/spec/stdlib/System/README.md` 2). The compiler's analysis makes the table
/// (`system-uses.txt`; a test of `puy-core` checks it).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SystemUses {
    /// The unit (`System.JSON`).
    pub unit: &'static str,
    /// The part (an index into the unit's `parts`), or [`NO_PART`] for the unit's own file.
    pub part: u32,
    /// The parts of `System` (indices into its `parts`).
    pub system: &'static [u32],
}

/// A file of a unit.
#[derive(Debug, Clone, Copy)]
pub struct File {
    /// The path relative to the directory of the units, with `/` between the parts
    /// (`System.Generics.Collections/List.Interface.inc`).
    pub path: &'static str,
    /// Where the text of the file is ([`File::text`] reads it).
    pub text: Text,
}

impl File {
    /// The text of the file, with empty lines in place of its documentation comments. The first
    /// read of a file of a unit unpacks the files of that unit.
    pub fn text(&self) -> &'static str {
        match self.text {
            Text::Plain(text) => text,
            Text::Packed { files, start, end } => &files.text()[start as usize..end as usize],
        }
    }

    /// The text of the file with its documentation comments, as it is written under `units/`.
    pub fn documented_text(&self) -> String {
        docs::join(self.text(), docs_of(self.path))
    }
}

/// The text of a [`File`].
#[derive(Debug, Clone, Copy)]
pub enum Text {
    /// The text as it is (the units the tests of the compiler make).
    Plain(&'static str),
    /// The bytes `start..end` of the unpacked files of the unit.
    Packed {
        files: &'static PackedFiles,
        start: u32,
        end: u32,
    },
}

/// The files of a unit (or the documentation comments of all) joined and compressed with Zstandard
/// by the build (`build.rs`).
#[derive(Debug)]
pub struct PackedFiles {
    zstd: &'static [u8],
    /// The unpacked text, kept until the process ends: a program that compiles more than once
    /// (`puy test`, the Playground) unpacks a unit only once.
    text: OnceLock<String>,
}

impl PackedFiles {
    const fn new(zstd: &'static [u8]) -> Self {
        PackedFiles {
            zstd,
            text: OnceLock::new(),
        }
    }

    fn text(&'static self) -> &'static str {
        self.text.get_or_init(|| {
            let bytes =
                shiguredo_zstd::decoder::decode(self.zstd).expect("the build compressed the text");
            String::from_utf8(bytes).expect("the build read the files as UTF-8")
        })
    }
}

/// A piece of the source of a unit: the bytes `start..end` of `files[file]`, of the part
/// `parts[part]` ([`NO_PART`] for a piece of the unit's own file).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Piece {
    pub file: u32,
    pub start: u32,
    pub end: u32,
    pub part: u32,
}

/// The [`Piece::part`] of a piece of the unit's own file, which is always read.
pub const NO_PART: u32 = u32::MAX;

impl Unit {
    /// The source of the unit with all its parts and its documentation comments, as it is written
    /// under `units/`. Unpacks the comments of all units: only for showing them.
    pub fn documented_source(&self) -> String {
        let whole = [Piece {
            file: 0,
            start: 0,
            end: self.files[0].text().len() as u32,
            part: NO_PART,
        }];
        let pieces = if self.pieces.is_empty() {
            &whole
        } else {
            self.pieces
        };
        pieces
            .iter()
            .map(|p| {
                let file = &self.files[p.file as usize];
                let lines_before = file.text()[..p.start as usize].matches('\n').count();
                let docs = skip_lines(docs_of(file.path), lines_before);
                docs::join(self.text(p), docs)
            })
            .collect()
    }

    /// The source of the unit with all its parts: the pieces joined, with empty lines in place of
    /// the documentation comments.
    pub fn source(&self) -> Cow<'static, str> {
        self.source_with(|_| true)
    }

    /// The source of the unit with the parts for which `read` is true: the pieces of the unit's
    /// own file and of those parts joined.
    pub fn source_with(&self, read: impl Fn(u32) -> bool) -> Cow<'static, str> {
        if self.pieces.is_empty() {
            return Cow::Borrowed(self.files[0].text());
        }
        Cow::Owned(self.pieces_with(read).map(|p| self.text(p)).collect())
    }

    /// The pieces of the unit's own file and of the parts for which `read` is true, in order.
    pub fn pieces_with(&self, read: impl Fn(u32) -> bool) -> impl Iterator<Item = &'static Piece> {
        self.pieces
            .iter()
            .filter(move |p| p.part == NO_PART || read(p.part))
    }

    /// The text of a piece.
    pub fn text(&self, p: &Piece) -> &'static str {
        &self.files[p.file as usize].text()[p.start as usize..p.end as usize]
    }
}

/// A name that a unit of Delphi has and the same unit of Puy does not provide (requirements
/// §8.6, `docs/spec/stdlib/README.md`): using it is E3022, which names the unit and says what to
/// use instead. Each unit lists its names in `units/<Name>.unavailable`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Unavailable {
    /// The unit name (`System.Contnrs`).
    pub unit: &'static str,
    /// The name as Delphi writes it (`TList`).
    pub name: &'static str,
    /// What to use instead, in the Markdown of a note (`` `TList<T>` or `TObjectList` ``).
    pub instead: &'static str,
}

include!(concat!(env!("OUT_DIR"), "/units.rs"));

/// The documentation comments of the file at `path` of a unit, on the lines they have in it
/// ([`docs::split`]).
fn docs_of(path: &str) -> &'static str {
    DOC_FILES
        .iter()
        .find(|(p, ..)| *p == path)
        .map_or("", |&(_, start, end)| {
            &DOCS.text()[start as usize..end as usize]
        })
}

/// The text after its first `n` lines.
fn skip_lines(text: &str, n: usize) -> &str {
    let len = text.split_inclusive('\n').take(n).map(str::len).sum();
    &text[len..]
}

mod docs;

mod date_types;
pub use date_types::DATE_TYPE_NAMES;

/// Standard library units whose interface exports `key` (a lowercase name, ending in `<` for a
/// reference with type arguments), in unit name order.
pub fn units_exporting(key: &str) -> &'static [&'static str] {
    PUBLIC_EXPORTS
        .binary_search_by_key(&key, |&(export, _)| export)
        .map_or(&[], |i| PUBLIC_EXPORTS[i].1)
}

/// Whether the part of `System` written in Pascal declares the member `member` (of any
/// visibility) in the helper `helper` (both compared ignoring ASCII case). The compiler reads the
/// files of that helper only when a file asks for such a member
/// (`docs/spec/stdlib/System/README.md`).
pub fn system_helper_declares(helper: &str, member: &str) -> bool {
    system_helper_members(helper).any(|m| m.eq_ignore_ascii_case(member))
}

/// The members the part of `System` written in Pascal declares in the helper `helper`.
pub fn system_helper_members(helper: &str) -> impl Iterator<Item = &'static str> {
    SYSTEM_HELPER_MEMBERS
        .iter()
        .filter(move |h| h.helper.eq_ignore_ascii_case(helper))
        .flat_map(|h| h.members.iter().copied())
}

/// The part of the unit `System` that declares the members of the helper `helper` (compared
/// ignoring ASCII case).
pub fn system_helper_part(helper: &str) -> Option<u32> {
    SYSTEM_HELPER_MEMBERS
        .iter()
        .find(|h| h.helper.eq_ignore_ascii_case(helper))
        .map(|h| h.part)
}

/// The part of the unit `System` that exports `name` (lowercase), visible in every file
/// without a `uses` (`docs/spec/stdlib/System/README.md`).
pub fn system_export_part(name: &str) -> Option<u32> {
    SYSTEM_EXPORTS
        .iter()
        .find(|(n, _)| *n == name)
        .map(|&(_, part)| part)
}

/// The part of the unit `System` that declares the type `name` (lowercase), which every file
/// sees without a `uses` (`TInstant`; `docs/spec/stdlib/System/README.md`).
pub fn system_type_part(name: &str) -> Option<u32> {
    SYSTEM_TYPES
        .iter()
        .find(|(n, _)| *n == name)
        .map(|&(_, part)| part)
}

/// The part of the unit `System` that a use of `name` (lowercase; a built-in helper or a name in
/// [`SYSTEM_EXPORTS`]) reads.
pub fn system_part(name: &str) -> Option<u32> {
    system_helper_part(name).or_else(|| system_export_part(name))
}

/// The parts of `System` the part `part` of `unit` ([`NO_PART`] for its own file) uses
/// ([`SystemUses`]).
pub fn system_parts_used(unit: &Unit, part: u32) -> &'static [u32] {
    SYSTEM_USES
        .iter()
        .find(|u| u.part == part && u.unit == unit.name)
        .map_or(&[], |u| u.system)
}

/// The unit of that name (compared ignoring ASCII case, as unit names are).
pub fn find(name: &str) -> Option<&'static Unit> {
    UNITS.iter().find(|u| u.name.eq_ignore_ascii_case(name))
}

/// Whether a unit of the standard library with this name is internal: only the units of the
/// standard library may use it (`docs/spec/units.md` 2.2). Its last part is `Native` (the Rust
/// part of a unit, `System.SysUtils.Native`) or `Internal` (`System.JSON.Internal`), ignoring ASCII
/// case. A unit of the package or a user's extension of such a name is not internal; the caller
/// checks that the unit belongs to the standard library.
pub fn is_internal_name(name: &str) -> bool {
    let last = name.rsplit('.').next().unwrap_or(name);
    name.contains('.')
        && (last.eq_ignore_ascii_case("Native") || last.eq_ignore_ascii_case("Internal"))
}

/// The names not provided that are written `name` (compared ignoring ASCII case, as identifiers
/// are), in the order of the units.
pub fn unavailable(name: &str) -> impl Iterator<Item = &'static Unavailable> + '_ {
    UNAVAILABLE
        .iter()
        .filter(move |u| u.name.eq_ignore_ascii_case(name))
}

// The check of the included files that the build runs (`build.rs` includes this module)
#[cfg(test)]
mod scan;

#[cfg(test)]
mod tests {
    use super::*;

    // Each unit's heading names the unit, so the table and the sources cannot drift apart.
    #[test]
    fn headings_match_names() {
        for u in UNITS {
            let heading = format!("unit {};", u.name);
            assert!(u.source().contains(&heading), "{}", u.name);
        }
    }

    // The packed text of every file with its documentation comments is the file under `units/`,
    // byte for byte: the ranges the build records in the unpacked texts are those of the files.
    #[test]
    fn packed_texts_are_the_files() {
        let units = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("units");
        for f in UNITS.iter().flat_map(|u| u.files) {
            let text = std::fs::read_to_string(units.join(f.path)).expect("the file of the unit");
            assert!(f.documented_text() == text, "{}", f.path);
        }
    }

    // `puy doc` gets the comments on their lines, in a unit with included files and in one
    // without, and the compiler gets none of them.
    #[test]
    fn documentation_is_apart_from_the_source() {
        for (unit, comment) in [
            ("System.SysUtils", "/// `C in CharSet`."),
            ("Puy.Process", "/// The kinds of the namespaces of Linux."),
        ] {
            let u = find(unit).expect("the unit");
            let (source, documented) = (u.source(), u.documented_source());
            assert!(!source.contains(comment), "{unit}");
            let line = documented.lines().position(|l| l.trim() == comment);
            let line = line.unwrap_or_else(|| panic!("{unit}: no {comment:?}"));
            assert_eq!(source.lines().nth(line), Some(""), "{unit}");
            assert_eq!(source.lines().count(), documented.lines().count(), "{unit}");
        }
    }

    // Lookup ignores ASCII case, as `uses` does (`docs/spec/units.md` 2.2).
    #[test]
    fn find_ignores_case() {
        assert_eq!(
            find("system.generics.collections").map(|u| u.name),
            Some("System.Generics.Collections")
        );
        assert!(find("System.Generics").is_none());
    }

    // A unit split into included files is joined in place of its `{$I}` lines: no `{$I}` is
    // left, every line of an included file is in the source, and the pieces follow one another.
    #[test]
    fn included_files_are_joined_in_place() {
        let u = find("System.Generics.Collections").expect("the unit");
        assert!(u.files.len() > 1, "the unit is split");
        let src = u.source();
        assert!(!src.contains("{$I "), "a {{$I}} is left");
        for f in &u.files[1..] {
            assert!(src.contains(f.text()), "{}", f.path);
        }
        assert!(src.starts_with("unit System.Generics.Collections;"));
        assert!(src.trim_end().ends_with("end."));
    }

    // A name not provided is found ignoring case, with its units in their order (requirements
    // §8.6); a member is listed with its class.
    #[test]
    fn unavailable_ignores_case() {
        let found: Vec<&str> = unavailable("tlist").map(|u| u.unit).collect();
        assert_eq!(found, ["System.Classes", "System.Contnrs"]);
        assert_eq!(unavailable("TObjectList").count(), 0);
        let found: Vec<&str> = unavailable("tmemorystream.MEMORY")
            .map(|u| u.unit)
            .collect();
        assert_eq!(found, ["System.Classes"]);
        assert_eq!(unavailable("Memory").count(), 0);
    }

    // Each unit's list of names not provided is the table in its specification, so that the
    // compiler and the documentation cannot drift apart (`docs/spec/stdlib/README.md`). Skipped
    // outside the repository (the published crate has no `docs/`).
    #[test]
    fn unavailable_names_are_in_the_spec() {
        let docs = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/spec/stdlib");
        if !docs.is_dir() {
            return;
        }
        for u in UNAVAILABLE {
            let path = docs.join(u.unit).join("README.md");
            let text = std::fs::read_to_string(&path)
                .unwrap_or_else(|e| panic!("{}: {e}", path.display()));
            let row = format!("| `{}` | {} |", u.name, u.instead);
            assert!(
                text.lines().any(|l| l.trim() == row),
                "{}: no row {row:?}",
                path.display()
            );
        }
    }
}
