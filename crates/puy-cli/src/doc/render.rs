//! The Markdown and the JSON of `puy doc` and `puy api-dump` (`docs/spec/doc-comments.md` 4, 5).

use puy_core::diagnostics::json::JsonWriter;
use puy_core::doc::{self, Decl, Lifetime, Place};
use puy_core::source::SourceMap;

use puy_core::doc::comment::{Comment, Item};

/// A unit to show.
pub struct Shown {
    /// Its name, from its path (`docs/spec/units.md` 2.2).
    pub name: String,
    pub origin: Origin,
    pub unit: doc::Unit,
}

/// Where a unit comes from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Origin {
    /// The package around the working directory (its name, when it has one)
    Package(Option<String>),
    Dependency(String),
    StandardLibrary,
    Extension,
}

impl Origin {
    fn name(&self) -> &'static str {
        match self {
            Origin::Package(_) => "package",
            Origin::Dependency(_) => "dependency",
            Origin::StandardLibrary => "standard_library",
            Origin::Extension => "extension",
        }
    }

    fn package(&self) -> Option<&str> {
        match self {
            Origin::Package(name) => name.as_deref(),
            Origin::Dependency(name) => Some(name),
            Origin::StandardLibrary | Origin::Extension => None,
        }
    }

    /// Whether its files are those the user sees: the sources of the others are in `puy`.
    fn has_files(&self) -> bool {
        matches!(self, Origin::Package(_) | Origin::Dependency(_))
    }
}

// ---- Markdown ----

/// The whole unit under a heading of level `level`: its comment, its declarations in one block,
/// then those with a comment one by one.
pub fn unit_markdown(shown: &Shown, level: usize) -> String {
    let mut out = heading(level, &shown.name);
    push_comment(&mut out, shown.unit.doc.as_ref(), level);
    let mut lines = Vec::new();
    for d in &shown.unit.decls {
        push_decl(&mut lines, d, "");
    }
    push_code(&mut out, &lines);
    for d in &shown.unit.decls {
        push_documented(&mut out, d, "", level + 1);
    }
    out
}

/// Declarations of one name in the unit, or in the type `parents` of it, under a heading of level
/// `level`: with all the members of a type, then those with a comment one by one. Only the first
/// may have a comment or members.
pub fn decl_markdown(shown: &Shown, parents: &str, decls: &[&Decl], level: usize) -> String {
    let first = decls[0];
    let path = qualified(parents, &first.names.join(", "));
    let mut out = heading(level, &format!("{}.{path}", shown.name));
    let mut lines = Vec::new();
    for d in decls {
        push_decl(&mut lines, d, "");
    }
    push_code(&mut out, &lines);
    push_comment(&mut out, first.doc.as_ref(), level);
    for m in &first.members {
        push_documented(&mut out, m, &path, level + 1);
    }
    out
}

/// A part of `d` for each comment in it: its own, then those of its members.
fn push_documented(out: &mut String, d: &Decl, parents: &str, level: usize) {
    if d.is_private() {
        return;
    }
    let path = qualified(parents, &d.names.join(", "));
    if d.doc.is_some() {
        out.push('\n');
        out.push_str(&heading(level, &path));
        push_code(out, &[with_lifetime(d)]);
        push_comment(out, d.doc.as_ref(), level);
    }
    for m in &d.members {
        push_documented(out, m, &path, level);
    }
}

fn heading(level: usize, title: &str) -> String {
    format!("{} {title}\n", "#".repeat(level))
}

fn qualified(parents: &str, name: &str) -> String {
    if parents.is_empty() {
        name.to_string()
    } else {
        format!("{parents}.{name}")
    }
}

fn push_code(out: &mut String, lines: &[String]) {
    if !lines.is_empty() {
        let code = lines.join("\n");
        // Longer than any fence in a multi-line string
        let mut fence = "```".to_string();
        while code.contains(&fence) {
            fence.push('`');
        }
        out.push_str(&format!("\n{fence}pascal\n{code}\n{fence}\n"));
    }
}

fn push_comment(out: &mut String, doc: Option<&doc::Comment>, level: usize) {
    let text = doc.map(|d| Comment::parse(d).markdown(level));
    if let Some(text) = text.filter(|t| !t.is_empty()) {
        out.push_str(&format!("\n{text}\n"));
    }
}

/// The lines of a declaration: with the members of a type but the private ones, and a line where
/// their visibility changes (the first are public).
fn push_decl(lines: &mut Vec<String>, d: &Decl, indent: &str) {
    lines.push(format!("{indent}{}", with_lifetime(d)));
    let Some(end) = &d.end else { return };
    let mut visibility = "public";
    let inner = format!("{indent}  ");
    for m in d.members.iter().filter(|m| !m.is_private()) {
        if let Some(v) = m.visibility.filter(|v| *v != visibility) {
            lines.push(format!("{indent}{v}"));
            visibility = v;
        }
        push_decl(lines, m, &inner);
    }
    lines.push(format!("{indent}{end}"));
}

/// The text of the declaration, for a class with how its instances are freed.
fn with_lifetime(d: &Decl) -> String {
    let note = match d.type_info.as_ref().and_then(|i| i.lifetime) {
        Some(Lifetime::ReferenceCounted) => " // reference counted: do not call Free",
        Some(Lifetime::Manual) => " // not reference counted: call Free",
        None => "",
    };
    format!("{}{note}", d.text)
}

// ---- JSON ----

/// The writer of the JSON, with the files the places are in.
pub struct Json<'a> {
    pub w: JsonWriter,
    pub sources: &'a SourceMap,
}

impl Json<'_> {
    /// A unit with the declarations given, each with the path of the type it is in.
    pub fn unit(&mut self, shown: &Shown, decls: &[(String, &Decl)]) {
        let files = shown.origin.has_files();
        self.w.begin_object();
        self.w.field_string("name", &shown.name);
        self.w.field_string("origin", shown.origin.name());
        self.w.field_opt_string("package", shown.origin.package());
        self.comment(shown.unit.doc.as_ref(), files);
        self.w.field_array("uses");
        for u in &shown.unit.uses {
            self.w.string(&u.name);
        }
        self.w.end_array().end_field();
        self.w.field_array("declarations");
        for (parents, d) in decls {
            self.decl(d, parents, files);
        }
        self.w.end_array().end_field();
        self.w.end_object();
    }

    /// One object for each name `d` declares.
    fn decl(&mut self, d: &Decl, parents: &str, files: bool) {
        for name in &d.names {
            let path = qualified(parents, name);
            self.w.begin_object();
            self.w.field_string("name", name);
            self.w.field_string("path", &path);
            self.w.field_string("kind", d.kind.name());
            self.w.field_opt_string("visibility", d.visibility);
            self.w.field_bool("class", d.of_class);
            self.w.field_string("declaration", &d.text);
            self.place(d.place, files);
            self.comment(d.doc.as_ref(), files);
            self.w.field_array("attributes");
            for a in &d.attributes {
                self.w.begin_object();
                self.w.field_string("name", &a.name);
                self.strings("arguments", &a.args);
                self.w.end_object();
            }
            self.w.end_array().end_field();
            self.w.field_opt_string("type", d.ty.as_deref());
            self.w.field_opt_string("value", d.value.as_deref());
            self.w.field_array("parameters");
            for p in &d.params {
                self.w.begin_object();
                self.w.field_string("name", &p.name);
                self.w.field_opt_string("mode", p.mode);
                self.w.field_opt_string("type", p.ty.as_deref());
                self.w.field_opt_string("default", p.default.as_deref());
                self.w.end_object();
            }
            self.w.end_array().end_field();
            self.strings("directives", &d.directives);
            match d.accessors {
                Some((read, write)) => {
                    self.w.field_bool("readable", read);
                    self.w.field_bool("writable", write);
                }
                None => {
                    self.w.field_null("readable");
                    self.w.field_null("writable");
                }
            }
            match &d.type_info {
                Some(i) => {
                    self.w.field_object("type_info");
                    self.w.field_string("form", i.form);
                    self.strings("type_parameters", &i.params);
                    self.strings("parents", &i.parents);
                    self.w
                        .field_opt_string("helper_for", i.helper_for.as_deref());
                    self.w
                        .field_opt_string("definition", i.definition.as_deref());
                    let lifetime = i.lifetime.map(|l| match l {
                        Lifetime::ReferenceCounted => "reference_counted",
                        Lifetime::Manual => "manual",
                    });
                    self.w.field_opt_string("lifetime", lifetime);
                    self.w.end_object().end_field();
                }
                None => {
                    self.w.field_null("type_info");
                }
            }
            self.w.field_array("members");
            for m in &d.members {
                self.decl(m, &path, files);
            }
            self.w.end_array().end_field();
            self.w.end_object();
        }
    }

    /// `file` and `line`, `null` for a unit whose source is in `puy`.
    fn place(&mut self, place: Place, files: bool) {
        if files {
            let file = &self.sources.get(place.file).path;
            self.w.field_string("file", file);
            self.w.field_number("line", place.line);
        } else {
            self.w.field_null("file");
            self.w.field_null("line");
        }
    }

    fn strings(&mut self, key: &str, list: &[String]) {
        self.w.field_array(key);
        for s in list {
            self.w.string(s);
        }
        self.w.end_array().end_field();
    }

    /// `doc`: the parts of the comment.
    fn comment(&mut self, doc: Option<&doc::Comment>, files: bool) {
        let Some(c) = doc.map(Comment::parse) else {
            self.w.field_null("doc");
            return;
        };
        self.w.field_object("doc");
        self.w.field_string("text", &c.text());
        self.w.field_string("body", &c.body);
        self.items("parameters", &c.parameters);
        self.w.field_opt_string("returns", c.returns.as_deref());
        self.items("raises", &c.raises);
        self.w.field_opt_string("examples", c.examples.as_deref());
        self.w.field_array("code_blocks");
        for b in &c.code_blocks {
            self.w.begin_object();
            self.w.field_string("info", &b.info);
            self.place(b.place, files);
            self.w.field_string("code", &b.code);
            self.w.field_opt_string("full_code", b.full_code.as_deref());
            self.w.end_object();
        }
        self.w.end_array().end_field();
        self.w.end_object().end_field();
    }

    fn items(&mut self, key: &str, items: &[Item]) {
        self.w.field_array(key);
        for i in items {
            self.w.begin_object();
            self.w.field_opt_string("name", i.name.as_deref());
            self.w.field_string("text", &i.text);
            self.w.end_object();
        }
        self.w.end_array().end_field();
    }
}
