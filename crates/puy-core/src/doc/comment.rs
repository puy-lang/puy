//! The Markdown of a documentation comment (`docs/spec/doc-comments.md` 2, 3): the fixed
//! headings, the code blocks and the hidden lines of the examples. A Markdown file is read the
//! same way for its examples (chapter 9).

use super::Place;
use crate::source::{FileId, SourceMap};
use puy_markdown::{Document, NodeId, NodeKind};

/// A documentation comment taken apart.
pub struct Comment {
    /// The lines shown (without the hidden ones), and the headings among them.
    lines: Vec<String>,
    /// The line of the comment (from 0) each line shown is.
    source_lines: Vec<usize>,
    headings: Vec<Heading>,
    /// The parts under the fixed headings; `body` is the rest.
    pub body: String,
    pub parameters: Vec<Item>,
    pub returns: Option<String>,
    pub raises: Vec<Item>,
    pub examples: Option<String>,
    pub code_blocks: Vec<CodeBlock>,
}

/// A heading outside any list or quote.
struct Heading {
    /// Its first line (from 0) among the lines shown, and how many lines it has: more than one
    /// for the form underlined with `=` or `-`.
    line: usize,
    count: usize,
    level: usize,
    title: String,
}

/// An item of the list under `# Parameters` or `# Raises`: `` - `Name`: text ``.
pub struct Item {
    /// `None` when the item does not start with a name in backticks.
    pub name: Option<String>,
    pub text: String,
    /// The line of the comment (from 0) it starts on.
    pub line: usize,
}

pub struct CodeBlock {
    /// The info string (`pascal no-run`).
    pub info: String,
    /// Where its first line is.
    pub place: Place,
    /// Without the hidden lines.
    pub code: String,
    /// With the hidden lines, their mark removed (`None` when there is none).
    pub full_code: Option<String>,
    /// The lines that run, the hidden ones among them without their mark.
    pub lines: Vec<CodeLine>,
}

/// A line of the code of an example: without its indent, it is the end of the line of the file at
/// `place`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CodeLine {
    pub place: Place,
    pub text: String,
}

/// The mark of the lines of an example that run but are not shown.
const HIDDEN: &str = "//#";

impl Comment {
    pub fn parse(comment: &super::Comment) -> Comment {
        let lines = comment.lines.iter().map(|l| (l.text.as_str(), l.place));
        Self::parse_lines(&lines.collect::<Vec<_>>())
    }

    /// The Markdown file `file` of `sources`, taken apart as a comment.
    pub fn parse_file(sources: &SourceMap, file: FileId) -> Comment {
        let source = sources.get(file);
        let lines: Vec<String> = (0..source.line_count())
            .map(|i| {
                let text = String::from_utf8_lossy(source.line_bytes(i));
                match text.strip_prefix('\u{feff}') {
                    // A byte order mark is no part of the text
                    Some(rest) if i == 0 => rest.to_string(),
                    _ => text.into_owned(),
                }
            })
            .collect();
        let lines: Vec<_> = lines
            .iter()
            .zip(1..)
            .map(|(text, line)| (text.as_str(), Place { file, line }))
            .collect();
        Self::parse_lines(&lines)
    }

    fn parse_lines(given: &[(&str, Place)]) -> Comment {
        let source: Vec<&str> = given.iter().map(|(text, _)| *text).collect();
        let doc = puy_markdown::parse(&source.join("\n"), &puy_markdown::Options::default());
        let mut hidden = vec![false; source.len()];
        let mut code_blocks = Vec::new();
        each_node(&doc, doc.root(), &mut |id| {
            let node = doc.node(id);
            let NodeKind::CodeBlock {
                fenced: true,
                info,
                literal,
            } = node.kind()
            else {
                return;
            };
            // The code starts on the line after the fence, which `line` counts from 1
            let first = node.line() as usize;
            let mut code = String::new();
            let mut full = String::new();
            let mut any_hidden = false;
            let mut lines = Vec::new();
            let is_pascal = info.split_whitespace().next() == Some("pascal");
            for (i, line) in literal.lines().enumerate() {
                let shown = line.trim_start();
                let from = full.len();
                match shown.strip_prefix(HIDDEN).filter(|_| is_pascal) {
                    Some(rest) => {
                        any_hidden = true;
                        if let Some(h) = hidden.get_mut(first + i) {
                            *h = true;
                        }
                        full.push_str(&line[..line.len() - shown.len()]);
                        full.push_str(rest.strip_prefix(' ').unwrap_or(rest));
                    }
                    None => {
                        code.push_str(line);
                        code.push('\n');
                        full.push_str(line);
                    }
                }
                if let Some((_, place)) = given.get(first + i) {
                    lines.push(CodeLine {
                        place: *place,
                        text: full[from..].to_string(),
                    });
                }
                full.push('\n');
            }
            let at = first.min(given.len() - 1);
            code_blocks.push(CodeBlock {
                info: info.clone(),
                place: given[at].1,
                code,
                full_code: any_hidden.then_some(full),
                lines,
            });
        });
        // Where each line is among those shown
        let shown_at = |line: usize| hidden[..line].iter().filter(|h| !**h).count();
        let headings: Vec<Heading> = doc
            .children(doc.root())
            .filter_map(|id| {
                let node = doc.node(id);
                let NodeKind::Heading { level, setext } = node.kind() else {
                    return None;
                };
                let line = node.line() as usize - 1;
                let count = if *setext {
                    1 + source[line..]
                        .iter()
                        .position(|l| is_underline(l))
                        .unwrap_or(0)
                } else {
                    1
                };
                Some(Heading {
                    line: shown_at(line),
                    count,
                    level: usize::from(*level),
                    title: inline_text(&doc, id),
                })
            })
            .collect();
        let lines: Vec<String> = source
            .iter()
            .zip(&hidden)
            .filter(|(_, h)| !**h)
            .map(|(l, _)| l.to_string())
            .collect();
        let source_lines = (0..source.len()).filter(|&i| !hidden[i]).collect();
        let mut out = Comment {
            lines,
            source_lines,
            headings,
            body: String::new(),
            parameters: Vec::new(),
            returns: None,
            raises: Vec::new(),
            examples: None,
            code_blocks,
        };
        out.split();
        out
    }

    /// The text of the last heading before the line `line` (from 0) of the comment; `None` before
    /// the first, and for one without text.
    pub fn heading_before(&self, line: usize) -> Option<&str> {
        let before = |h: &&Heading| self.source_lines[h.line] < line;
        let last = self.headings.iter().take_while(before).last()?;
        Some(last.title.trim()).filter(|t| !t.is_empty())
    }

    /// Fills the parts: each fixed heading goes up to the next heading of level 1.
    fn split(&mut self) {
        let tops: Vec<&Heading> = self.headings.iter().filter(|h| h.level == 1).collect();
        let end_of_first = tops.first().map_or(self.lines.len(), |h| h.line);
        let mut body = vec![text(&self.lines[..end_of_first])];
        for (i, h) in tops.iter().enumerate() {
            let end = tops.get(i + 1).map_or(self.lines.len(), |n| n.line);
            let start = h.line + h.count;
            let under = &self.lines[start..end];
            let items = || {
                items(under).into_iter().map(|i| Item {
                    line: self.source_lines[start + i.line],
                    ..i
                })
            };
            match h.title.as_str() {
                "Parameters" => self.parameters.extend(items()),
                "Returns" => append(&mut self.returns, text(under)),
                "Raises" => self.raises.extend(items()),
                "Examples" => append(&mut self.examples, text(under)),
                _ => body.push(text(&self.lines[h.line..end])),
            }
        }
        body.retain(|b| !b.is_empty());
        self.body = body.join("\n\n");
    }

    /// The Markdown shown under a heading of level `under`: the headings of the comment go below
    /// it, the deepest as bold text.
    pub fn markdown(&self, under: usize) -> String {
        let mut out = Vec::new();
        let mut line = 0;
        for h in &self.headings {
            out.extend(self.lines[line..h.line].iter().cloned());
            let level = h.level + under;
            // The heading as written, without its marks
            let title = if h.count > 1 {
                self.lines[h.line..h.line + h.count - 1]
                    .iter()
                    .map(|l| l.trim())
                    .collect::<Vec<_>>()
                    .join(" ")
            } else {
                let l = self.lines[h.line].trim().trim_start_matches('#').trim();
                // The closing `#`s are after a space, or all there is
                let open = l.trim_end_matches('#');
                if open.is_empty() || open.ends_with([' ', '\t']) {
                    open.trim_end().to_string()
                } else {
                    l.to_string()
                }
            };
            out.push(if level <= 6 {
                format!("{} {title}", "#".repeat(level)).trim_end().into()
            } else {
                format!("**{title}**")
            });
            line = h.line + h.count;
        }
        out.extend(self.lines[line..].iter().cloned());
        text(&out)
    }

    /// The whole comment as shown, with its headings as written.
    pub fn text(&self) -> String {
        text(&self.lines)
    }
}

/// Adds a part under a heading written once more.
fn append(to: &mut Option<String>, part: String) {
    match to {
        Some(t) => {
            t.push_str("\n\n");
            t.push_str(&part);
        }
        None => *to = Some(part),
    }
}

/// The lines without the blank ones around them.
fn text<S: AsRef<str>>(lines: &[S]) -> String {
    let blank = |l: &S| l.as_ref().trim().is_empty();
    let first = lines.iter().position(|l| !blank(l)).unwrap_or(lines.len());
    let last = lines
        .iter()
        .rposition(|l| !blank(l))
        .map_or(first, |i| i + 1);
    let lines: Vec<&str> = lines[first..last].iter().map(AsRef::as_ref).collect();
    lines.join("\n")
}

fn is_underline(line: &str) -> bool {
    let t = line.trim();
    !t.is_empty() && (t.chars().all(|c| c == '=') || t.chars().all(|c| c == '-'))
}

fn each_node(doc: &Document, id: NodeId, f: &mut impl FnMut(NodeId)) {
    f(id);
    for child in doc.children(id) {
        each_node(doc, child, f);
    }
}

fn inline_text(doc: &Document, id: NodeId) -> String {
    let mut out = String::new();
    each_node(doc, id, &mut |id| match doc.node(id).kind() {
        NodeKind::Text(t) | NodeKind::Code(t) => out.push_str(t),
        NodeKind::SoftBreak | NodeKind::HardBreak => out.push(' '),
        _ => {}
    });
    out
}

/// The items of the lists in `lines`, with their lines among these.
fn items(lines: &[String]) -> Vec<Item> {
    let doc = puy_markdown::parse(&lines.join("\n"), &puy_markdown::Options::default());
    // An item goes up to the next block of the document or of its list
    let mut starts = Vec::new();
    let mut ends = Vec::new();
    for block in doc.children(doc.root()) {
        let node = doc.node(block);
        ends.push(node.line() as usize - 1);
        if matches!(node.kind(), NodeKind::List { .. }) {
            for item in doc.children(block) {
                starts.push(doc.node(item).line() as usize - 1);
            }
        }
    }
    ends.extend(&starts);
    ends.push(lines.len());
    ends.sort_unstable();
    starts
        .iter()
        .map(|&start| {
            let end = ends.get(ends.partition_point(|&e| e <= start)).copied();
            Item {
                line: start,
                ..item(&lines[start..end.unwrap_or(lines.len())])
            }
        })
        .collect()
}

/// Takes apart the item in `lines`, the first starting with its mark (`-`, `1.`).
fn item(lines: &[String]) -> Item {
    let first = lines[0].trim_start();
    let mark = first.find([' ', '\t']).unwrap_or(first.len());
    let first = first[mark..].trim_start();
    let indent = lines[0].len() - first.len();
    let mut out = vec![first.to_string()];
    for l in &lines[1..] {
        let blanks = l.len() - l.trim_start_matches([' ', '\t']).len();
        out.push(l[blanks.min(indent)..].to_string());
    }
    let named = code_span(first)
        .filter(|(name, _)| !name.is_empty())
        .map(|(name, rest)| {
            let rest = rest.trim_start();
            (
                name.to_string(),
                rest.strip_prefix(':')
                    .unwrap_or(rest)
                    .trim_start()
                    .to_string(),
            )
        });
    let name = named.map(|(name, rest)| {
        out[0] = rest;
        name
    });
    Item {
        name,
        text: text(&out),
        line: 0,
    }
}

/// The code span `text` starts with, without the spaces around it, and what is after it.
fn code_span(text: &str) -> Option<(&str, &str)> {
    let after = text.trim_start_matches('`');
    let run = text.len() - after.len();
    if run == 0 {
        return None;
    }
    let mut at = 0;
    loop {
        at += after[at..].find('`')?;
        let rest = after[at..].trim_start_matches('`');
        let n = after.len() - at - rest.len();
        if n == run {
            return Some((after[..at].trim(), rest));
        }
        at += n;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::doc::CommentLine;
    use crate::source::{FileId, TextRange};

    fn parse(source: &str) -> Comment {
        let lines = source
            .lines()
            .zip(10..)
            .map(|(text, line)| CommentLine {
                text: text.to_string(),
                range: TextRange::default(),
                place: Place {
                    file: FileId(0),
                    line,
                },
            })
            .collect();
        Comment::parse(&crate::doc::Comment { lines })
    }

    // Headings go below the one they are shown under, whatever their form; a `#` in code is no
    // heading, and a level past 6 becomes bold text.
    #[test]
    fn headings_are_demoted() {
        let c = parse("A `#` b\n===\n\n```\n# code\n```\n\n## C# ##\n\n###### Deep");
        assert_eq!(
            c.markdown(2),
            "### A `#` b\n\n```\n# code\n```\n\n#### C#\n\n**Deep**"
        );
    }

    // The items keep their continuation lines, and one without a name in backticks has none.
    #[test]
    fn parameters_are_items() {
        let c = parse(
            "# Parameters\n\n- `A`: one\n  two\n- plain: x\n\n  more\n* `B` three\n* `` C ``: four\n* ```` five\n\n# Notes\n\nn",
        );
        let items: Vec<(Option<&str>, &str)> = c
            .parameters
            .iter()
            .map(|i| (i.name.as_deref(), i.text.as_str()))
            .collect();
        assert_eq!(
            items,
            [
                (Some("A"), "one\ntwo"),
                (None, "plain: x\n\nmore"),
                (Some("B"), "three"),
                (Some("C"), "four"),
                (None, "```` five")
            ]
        );
        assert_eq!(c.body, "# Notes\n\nn");
    }

    // Only spaces and tabs are the indent of a continuation line: a full-width space is text.
    #[test]
    fn full_width_space_in_an_item() {
        let c = parse("# Parameters\n\n- `A`: x\n\u{3000}y");
        assert_eq!(c.parameters[0].text, "x\n\u{3000}y");
    }

    // A `//#` line of a `pascal` block is not shown but stays in the full code; in another
    // language it is a line like any other. The place is that of the first line of the code.
    #[test]
    fn hidden_lines() {
        let c = parse("```pascal no-run\n//# Setup;\nRun;\n```\n\n```text\n//# x\n```");
        assert_eq!(
            c.text(),
            "```pascal no-run\nRun;\n```\n\n```text\n//# x\n```"
        );
        assert_eq!(c.code_blocks[0].info, "pascal no-run");
        assert_eq!(c.code_blocks[0].place.line, 11);
        assert_eq!(c.code_blocks[0].code, "Run;\n");
        assert_eq!(
            c.code_blocks[0].full_code.as_deref(),
            Some("Setup;\nRun;\n")
        );
        let lines: Vec<(u32, &str)> = c.code_blocks[0]
            .lines
            .iter()
            .map(|l| (l.place.line, l.text.as_str()))
            .collect();
        assert_eq!(lines, [(11, "Setup;"), (12, "Run;")]);
        assert_eq!(c.code_blocks[1].code, "//# x\n");
        assert_eq!(c.code_blocks[1].full_code, None);
    }
}
