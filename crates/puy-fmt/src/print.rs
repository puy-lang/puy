//! The printer (`docs/design/formatter.md` 3.3, `docs/spec/fmt.md` 1.2): lays a [`Doc`] out in
//! lines within the width.
//!
//! Wadler's algorithm with an explicit stack, so that a deep document does not use the Rust
//! stack: a group is flat when it fits, as flat, on the rest of the line up to the next line
//! break after it, and broken otherwise, deciding from the outside in.

use puy_core::source::TextSize;

use crate::doc::Doc;
use crate::width::str_width;

/// The spaces of one level of indentation.
pub(crate) const INDENT_WIDTH: usize = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    Flat,
    Break,
}

/// A part still to print: (indentation in columns, mode, part).
type Cmd<'a> = (usize, Mode, &'a Doc);

/// Lays `doc` out within `width` columns (counted with [`str_width`]). A text wider than the
/// width is not split, and runs over it. No line ends with spaces or tabs written by the printer.
#[cfg(test)]
pub(crate) fn print(doc: &Doc, width: usize) -> String {
    print_marked(doc, width).0
}

/// [`print`], with where each [`Doc::Mark`] is in the output: its key and the byte offset.
pub(crate) fn print_marked(doc: &Doc, width: usize) -> (String, Vec<(TextSize, usize)>) {
    let mut marks = Vec::new();
    let mut p = Printer {
        out: String::new(),
        column: 0,
        line_indent: 0,
        pending_indent: None,
    };
    let mut stack: Vec<Cmd<'_>> = vec![(0, Mode::Break, doc)];
    while let Some((indent, mode, doc)) = stack.pop() {
        match doc {
            Doc::Text(s) => p.write(s),
            Doc::Verbatim(s) => p.write_verbatim(s),
            Doc::Multiline {
                text,
                source_indent,
            } => {
                let shift = p.line_indent as isize - *source_indent as isize;
                p.write_verbatim(&shift_lines(text, shift));
            }
            Doc::Concat(parts) => stack.extend(parts.iter().rev().map(|d| (indent, mode, d))),
            Doc::Indent(levels, inner) => {
                stack.push((indent + usize::from(*levels) * INDENT_WIDTH, mode, inner));
            }
            Doc::FromLine(inner) => stack.push((p.line_indent, mode, inner)),
            Doc::Group(inner) => {
                let mode = if mode == Mode::Flat
                    || fits(inner, &stack, width as isize - p.column as isize)
                {
                    Mode::Flat
                } else {
                    Mode::Break
                };
                stack.push((indent, mode, inner));
            }
            Doc::Line | Doc::SoftLine if mode == Mode::Flat => {
                if matches!(doc, Doc::Line) {
                    p.write(" ");
                }
            }
            Doc::Line | Doc::SoftLine | Doc::HardLine => p.newline(indent),
            Doc::Mark(key) => marks.push((*key, p.out.len())),
        }
    }
    (p.out, marks)
}

/// Whether `doc`, flat, and then the parts on `rest` up to the next line break fit in
/// `remaining` columns. A line break inside `doc` itself (`HardLine`, a `Verbatim` with a line
/// break) means it cannot be flat.
fn fits(doc: &Doc, rest: &[Cmd<'_>], mut remaining: isize) -> bool {
    if remaining < 0 {
        return false;
    }
    let mut stack: Vec<(Mode, &Doc)> = vec![(Mode::Flat, doc)];
    let mut rest = rest.iter().rev();
    loop {
        let (mode, doc) = match stack.pop() {
            Some(next) => next,
            None => match rest.next() {
                Some(&(_, mode, doc)) => (mode, doc),
                None => return true,
            },
        };
        match doc {
            Doc::Text(s) => remaining -= str_width(s) as isize,
            Doc::Verbatim(s) | Doc::Multiline { text: s, .. } => match s.split_once('\n') {
                Some(_) if mode == Mode::Flat => return false,
                Some((first, _)) => return remaining >= str_width(first) as isize,
                None => remaining -= str_width(s) as isize,
            },
            Doc::Concat(parts) => stack.extend(parts.iter().rev().map(|d| (mode, d))),
            Doc::Indent(_, inner) | Doc::FromLine(inner) | Doc::Group(inner) => {
                stack.push((mode, inner));
            }
            Doc::Mark(_) => {}
            Doc::Line | Doc::SoftLine | Doc::HardLine if mode == Mode::Break => return true,
            Doc::HardLine => return false,
            Doc::Line => remaining -= 1,
            Doc::SoftLine => {}
        }
        if remaining < 0 {
            return false;
        }
    }
}

struct Printer {
    out: String,
    /// The display width of the current line so far (with the indentation still to write).
    column: usize,
    /// The indentation of the current line, in columns (for [`Doc::Multiline`]).
    line_indent: usize,
    /// The indentation of the current line, written before its first text (so that an empty line
    /// gets none).
    pending_indent: Option<usize>,
}

impl Printer {
    fn write(&mut self, s: &str) {
        if s.is_empty() {
            return;
        }
        self.flush_indent();
        self.out.push_str(s);
        self.column += str_width(s);
    }

    fn write_verbatim(&mut self, s: &str) {
        match s.rsplit_once('\n') {
            Some((_, last)) => {
                self.flush_indent();
                self.out.push_str(s);
                self.column = str_width(last);
                self.line_indent = last.len() - last.trim_start_matches([' ', '\t']).len();
            }
            None => self.write(s),
        }
    }

    fn newline(&mut self, indent: usize) {
        let kept = self.out.trim_end_matches([' ', '\t']).len();
        self.out.truncate(kept);
        self.out.push('\n');
        self.pending_indent = Some(indent);
        self.column = indent;
        self.line_indent = indent;
    }

    fn flush_indent(&mut self) {
        if let Some(n) = self.pending_indent.take() {
            self.out.extend(std::iter::repeat_n(' ', n));
        }
    }
}

/// The lines of a multi-line string literal after the first, moved `shift` columns to the right
/// (to the left when negative), so that the literal keeps its value (`docs/design/formatter.md`
/// 4.5): its closing line moves with its body. Moving left needs that many spaces or tabs at the
/// start of every line that is not empty; when one has fewer, the text is kept as it is.
fn shift_lines(text: &str, shift: isize) -> String {
    let Some((first, rest)) = text.split_once('\n') else {
        return text.to_string();
    };
    let lines: Vec<&str> = rest.split('\n').collect();
    let moved: Option<Vec<String>> = lines
        .iter()
        .map(|line| {
            if line.is_empty() || shift == 0 {
                Some(line.to_string())
            } else if shift > 0 {
                Some(format!("{}{line}", " ".repeat(shift.unsigned_abs())))
            } else {
                let n = shift.unsigned_abs();
                let blank = line
                    .bytes()
                    .take_while(|b| matches!(b, b' ' | b'\t'))
                    .count();
                (blank >= n).then(|| line[n..].to_string())
            }
        })
        .collect();
    match moved {
        Some(lines) => format!("{first}\n{}", lines.join("\n")),
        None => text.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(s: &str) -> Doc {
        Doc::text(s)
    }

    /// `f(a, b, c)` as a list that breaks one item to a line (`docs/design/formatter.md` 3.5).
    fn call(items: &[&str]) -> Doc {
        let mut inner = vec![Doc::SoftLine];
        for (i, item) in items.iter().enumerate() {
            if i > 0 {
                inner.push(t(","));
                inner.push(Doc::Line);
            }
            inner.push(t(item));
        }
        Doc::group(Doc::concat(vec![
            t("f("),
            Doc::indent(1, Doc::concat(inner)),
            Doc::SoftLine,
            t(")"),
        ]))
    }

    // A group that fits on the line stays flat; one that does not breaks all its lines.
    #[test]
    fn group_is_flat_only_when_it_fits() {
        let doc = call(&["alpha", "beta"]);
        assert_eq!(print(&doc, 100), "f(alpha, beta)");
        assert_eq!(print(&doc, 14), "f(alpha, beta)");
        assert_eq!(print(&doc, 13), "f(\n  alpha,\n  beta\n)");
    }

    // The width is counted in display columns: wide characters count 2.
    #[test]
    fn width_counts_wide_characters() {
        let doc = call(&["'日本'"]);
        assert_eq!(print(&doc, 9), "f('日本')");
        assert_eq!(print(&doc, 8), "f(\n  '日本'\n)");
    }

    // What follows a group on the same line counts toward whether the group fits.
    #[test]
    fn text_after_group_counts() {
        let doc = Doc::concat(vec![call(&["a", "b"]), t(";")]);
        assert_eq!(print(&doc, 8), "f(a, b);");
        assert_eq!(print(&doc, 7), "f(\n  a,\n  b\n);");
    }

    // A hard line break inside a group keeps it from being flat, even when it is short.
    #[test]
    fn hard_line_breaks_group() {
        let doc = Doc::group(Doc::concat(vec![
            t("a"),
            Doc::Line,
            t("b"),
            Doc::HardLine,
            t("c"),
        ]));
        assert_eq!(print(&doc, 100), "a\nb\nc");
    }

    // An inner group is decided on its own once the outer one is broken.
    #[test]
    fn inner_group_decided_after_outer_breaks() {
        let doc = Doc::group(Doc::concat(vec![
            t("begin"),
            Doc::indent(1, Doc::concat(vec![Doc::Line, call(&["x", "y"])])),
            Doc::Line,
            t("end"),
        ]));
        assert_eq!(print(&doc, 20), "begin f(x, y) end");
        assert_eq!(print(&doc, 12), "begin\n  f(x, y)\nend");
        assert_eq!(print(&doc, 8), "begin\n  f(\n    x,\n    y\n  )\nend");
    }

    // Empty lines get no indentation, and no line ends with spaces.
    #[test]
    fn no_trailing_whitespace() {
        let doc = Doc::indent(
            1,
            Doc::concat(vec![
                t("a"),
                Doc::HardLine,
                Doc::HardLine,
                t("b "),
                Doc::HardLine,
                t("c"),
            ]),
        );
        assert_eq!(print(&doc, 100), "a\n\n  b\n  c");
    }

    // A verbatim part keeps its lines as they are and forbids a flat group around it; the
    // column after it is the width of its last line.
    #[test]
    fn verbatim_keeps_lines() {
        let doc = Doc::concat(vec![
            Doc::indent(
                1,
                Doc::concat(vec![Doc::HardLine, Doc::verbatim("{ one\r\n   two }")]),
            ),
            call(&["a"]),
        ]);
        assert_eq!(print(&doc, 100), "\n  { one\n   two }f(a)");
        assert_eq!(print(&doc, 10), "\n  { one\n   two }f(\n  a\n)");
        let flat = Doc::group(Doc::concat(vec![
            t("x"),
            Doc::Line,
            Doc::verbatim("{a\nb}"),
        ]));
        assert_eq!(print(&flat, 100), "x\n{a\nb}");
    }

    // A text wider than the width is not split; the line runs over.
    #[test]
    fn long_text_runs_over() {
        let doc = Doc::concat(vec![t("'a long string literal'"), Doc::HardLine, t("x")]);
        assert_eq!(print(&doc, 5), "'a long string literal'\nx");
    }

    // The line breaks inside a `FromLine` are indented from the line it starts on, not from the
    // indentation of the parts around it.
    #[test]
    fn from_line_indents_from_its_line() {
        let doc = Doc::concat(vec![
            t("x :="),
            Doc::indent(
                2,
                Doc::concat(vec![
                    Doc::text(" "),
                    Doc::from_line(call(&["alpha", "beta"])),
                    Doc::HardLine,
                    t("y"),
                ]),
            ),
        ]);
        assert_eq!(
            print(&doc, 12),
            "x := f(
  alpha,
  beta
)
    y"
        );
    }

    // Printing does not recurse: a document nested far deeper than the Rust stack would allow
    // prints.
    #[test]
    fn deep_document_does_not_recurse() {
        let mut doc = t("x");
        for _ in 0..200_000 {
            doc = Doc::group(Doc::indent(0, Doc::concat(vec![doc])));
        }
        assert_eq!(print(&doc, 100), "x");
        std::mem::forget(doc); // dropping it would recurse
    }
}
