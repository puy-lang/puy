//! The warnings on the documentation comments of a unit (`docs/spec/doc-comments.md` 7).

use super::comment::{self, Item};
use super::{Comment, CommentLine, Decl, Kind, Unit, xmldoc};
use crate::diagnostics::{Code, Diagnostic, DiagnosticSink, Fix, Stage, TextEdit};
use crate::sema::without_type_args;
use crate::source::{FileId, Span, TextRange, TextSize};

/// Checks the comments of `unit`, read from `file` (`bytes`). `is_exception` tells whether
/// `# Raises` can name a class.
pub(crate) fn check(
    unit: &Unit,
    file: FileId,
    bytes: &[u8],
    is_exception: &dyn Fn(&str) -> bool,
    sink: &mut DiagnosticSink,
) {
    let mut c = Checker {
        file,
        bytes,
        is_exception,
        sink,
    };
    if let Some(doc) = &unit.doc {
        c.comment(doc, None);
    }
    c.decls(&unit.decls);
}

struct Checker<'a> {
    file: FileId,
    bytes: &'a [u8],
    is_exception: &'a dyn Fn(&str) -> bool,
    sink: &'a mut DiagnosticSink,
}

impl Checker<'_> {
    fn decls(&mut self, decls: &[Decl]) {
        for d in decls {
            if let Some(doc) = &d.doc {
                self.comment(doc, Some(d));
            } else if let Some(doc) = &d.forward_doc {
                let name = &d.names[0];
                let declared = Span::new(self.file, d.name_range);
                self.warn(
                    49,
                    format!("the comment of the forward declaration of `{name}` is not used"),
                    whole(&doc.lines),
                    |diag| {
                        diag.with_secondary(declared, "declared here")
                            .with_note(format!(
                                "move the comment above the full declaration of `{name}`"
                            ))
                    },
                );
            }
            self.decls(&d.members);
        }
    }

    /// `of`: the declaration of the comment (`None` for the unit's).
    fn comment(&mut self, doc: &Comment, of: Option<&Decl>) {
        // The comment above the attributes and the one below them are apart in the source
        let parts: Vec<Part> = doc
            .lines
            .chunk_by(|a, b| a.place.file == b.place.file && a.place.line + 1 == b.place.line)
            .map(Part::new)
            .collect();
        // The text of the part below would go under the last heading of the one above
        let apart = parts[..parts.len() - 1].iter().any(Part::has_heading);
        let mut xml = false;
        for part in &parts {
            xml |= self.xml(part, !apart);
        }
        if xml || !doc.lines.iter().any(|l| is_heading(&l.text)) {
            return;
        }
        let parsed = comment::Comment::parse(doc);
        if let Some(d) = of
            && let Some(names) = parameters(d)
        {
            for item in &parsed.parameters {
                self.parameter(doc, item, d, &names);
            }
        }
        for item in &parsed.raises {
            let Some(name) = &item.name else { continue };
            let class = without_type_args(name).replace('&', "");
            if !(self.is_exception)(&class) {
                self.warn(
                    47,
                    format!("no exception class named `{name}` was found"),
                    name_range(doc, item, name),
                    |diag| {
                        diag.with_note(
                            "the units this unit uses, directly or through other units, are searched",
                        )
                    },
                );
            }
        }
    }

    fn parameter(&mut self, doc: &Comment, item: &Item, d: &Decl, names: &[&str]) {
        let Some(name) = &item.name else { return };
        let written = name.strip_prefix('&').unwrap_or(name);
        if names.iter().any(|n| {
            n.strip_prefix('&')
                .unwrap_or(n)
                .eq_ignore_ascii_case(written)
        }) {
            return;
        }
        let of = d.names.first().map_or("", String::as_str);
        self.warn(
            46,
            format!("`{of}` has no parameter named `{name}`"),
            name_range(doc, item, name),
            |diag| match names {
                [] => diag,
                _ => diag.with_note(format!("it takes `{}`", names.join(", "))),
            },
        );
    }

    /// W0048 for the XML in a part of a comment, with the conversion if `fix`.
    fn xml(&mut self, part: &Part, fix: bool) -> bool {
        let lines = part.lines;
        let Some((line, at)) = part.xml.clone() else {
            return false;
        };
        let start = text_start(&lines[line]);
        let offset = |n: usize| start + TextSize::from(n as u32);
        let range = whole(lines);
        let edit = part.markdown.as_ref().filter(|_| fix).map(|markdown| {
            let from = usize::from(range.start());
            let line_start = self.bytes[..from]
                .iter()
                .rposition(|b| matches!(b, b'\n' | b'\r'))
                .map_or(0, |i| i + 1);
            // Only blanks are before the comment on its line (and a BOM)
            let indent: String = self.bytes[line_start..from]
                .iter()
                .filter(|b| matches!(b, b' ' | b'\t'))
                .map(|&b| b as char)
                .collect();
            let lines: Vec<String> = markdown
                .iter()
                .map(|l| match l.as_str() {
                    "" => "///".to_string(),
                    l => format!("/// {l}"),
                })
                .collect();
            TextEdit::replace(self.file, range, lines.join(&format!("\n{indent}")))
        });
        self.warn(
            48,
            "documentation comments are written in Markdown, not XML".to_string(),
            TextRange::new(offset(at.start), offset(at.end)),
            |diag| match edit {
                Some(edit) => diag.with_fix(Fix::safe("convert the comment to Markdown", vec![edit])),
                None => diag.with_note(
                    "write the parts under the headings `# Parameters`, `# Returns`, `# Raises` and `# Examples`",
                ),
            },
        );
        true
    }

    fn warn(
        &mut self,
        code: u16,
        message: String,
        range: TextRange,
        more: impl FnOnce(Diagnostic) -> Diagnostic,
    ) {
        let d = Diagnostic::warning(Code::W(code), message, Stage::Sema)
            .with_primary(Span::new(self.file, range), "");
        self.sink.push(more(d));
    }
}

/// The lines of a comment that follow one another in the source.
struct Part<'a> {
    lines: &'a [CommentLine],
    /// The first tag of XML: its line and its bytes there.
    xml: Option<(usize, std::ops::Range<usize>)>,
    /// What the XML is converted to, if there is one way.
    markdown: Option<Vec<String>>,
}

impl Part<'_> {
    fn new(lines: &[CommentLine]) -> Part<'_> {
        let text: Vec<&str> = lines.iter().map(|l| l.text.as_str()).collect();
        let xml = xmldoc::find(&text);
        let markdown = xml.as_ref().and_then(|_| xmldoc::convert(&text));
        Part {
            lines,
            xml,
            markdown,
        }
    }

    /// Whether it has a heading once converted.
    fn has_heading(&self) -> bool {
        match &self.markdown {
            Some(m) => m.iter().any(|l| is_heading(l)),
            None => self.lines.iter().any(|l| is_heading(&l.text)),
        }
    }
}

/// Whether a line can be a heading: a comment without one has nothing to check.
fn is_heading(line: &str) -> bool {
    let line = line.trim_start();
    line.starts_with('#') || line.starts_with('=')
}

/// The names `# Parameters` can describe. `None` for a declaration whose parameters are not
/// written in it (a variable or an event of a procedural type, an alias).
fn parameters(d: &Decl) -> Option<Vec<&str>> {
    let mut names: Vec<&str> = d.params.iter().map(|p| p.name.as_str()).collect();
    names.extend(d.other_params.iter().map(String::as_str));
    match d.kind {
        Kind::Procedure
        | Kind::Function
        | Kind::Constructor
        | Kind::Destructor
        | Kind::Operator => Some(names),
        Kind::Property => (!names.is_empty()).then_some(names),
        Kind::Type => {
            let info = d.type_info.as_ref()?;
            names.extend(info.params.iter().map(String::as_str));
            (!matches!(info.form, "alias" | "distinct" | "class_reference")).then_some(names)
        }
        _ => None,
    }
}

/// Where the text of the line starts.
fn text_start(line: &CommentLine) -> TextSize {
    line.range.end() - TextSize::of(line.text.as_str())
}

/// The range of the lines, which are not empty.
fn whole(lines: &[CommentLine]) -> TextRange {
    let first = &lines[0];
    let last = &lines[lines.len() - 1];
    TextRange::new(first.range.start(), last.range.end())
}

/// Where the name of `item` is, without its backticks.
fn name_range(doc: &Comment, item: &Item, name: &str) -> TextRange {
    let line = &doc.lines[item.line];
    // The mark of the item has no backtick
    let span = line.text.find('`').unwrap_or(0);
    let at = line.text.len() - line.text[span..].trim_start_matches(['`', ' ', '\t']).len();
    let start = text_start(line) + TextSize::from(at as u32);
    TextRange::at(start, TextSize::of(name))
}
