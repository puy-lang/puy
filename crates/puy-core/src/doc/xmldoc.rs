//! The XML form of the documentation comments of Delphi (`docs/spec/doc-comments.md` 7.3): where
//! a comment uses it, and its conversion to the Markdown of this implementation.

use std::fmt::Write as _;

use puy_markdown::{NodeKind, Options};

/// Elements with a part of the documentation each, which start a line.
const SECTIONS: &[&str] = &["summary", "remarks", "returns", "example", "value"];

/// How deep elements can be nested in a comment that is converted.
const MAX_DEPTH: usize = 32;

/// The first XML documentation tag in the lines of a comment: its line (from 0) and its bytes
/// there. Tags in the code of the Markdown and other HTML do not count.
pub fn find(lines: &[&str]) -> Option<(usize, std::ops::Range<usize>)> {
    if !lines.iter().any(|l| l.contains('<')) {
        return None;
    }
    let source = lines.join("\n");
    let doc = puy_markdown::parse(&source, &Options::default());
    // In the order of the document, so that the first tag that counts is the answer
    let mut html = Vec::new();
    let mut nodes = vec![doc.root()];
    while let Some(id) = nodes.pop() {
        let node = doc.node(id);
        let block = node.line() as usize - 1;
        match node.kind() {
            NodeKind::HtmlBlock { literal } => html.push((block, literal.as_str(), true)),
            NodeKind::HtmlInline(literal) => html.push((block, literal.as_str(), false)),
            _ => {}
        }
        let at = nodes.len();
        nodes.extend(doc.children(id));
        nodes[at..].reverse();
    }
    // `<summary>` is also what HTML shows of `<details>`
    let details = html.iter().any(|(_, h, _)| h.contains("<details"));
    // An inline tag has only the line of its paragraph: it is searched after the one before it
    let mut after = (0, 0);
    for (block, literal, is_block) in html {
        let mut line = block;
        let mut counted = 0;
        for (at, _) in literal.match_indices('<') {
            line += literal[counted..at].matches('\n').count();
            counted = at;
            let Some((name, attributes)) = open_tag(&literal[at + 1..]) else {
                continue;
            };
            // The tag as written on its first line
            let tag = &literal[at..at + 1 + name.len() + attributes.len() + 1];
            let tag = tag.split('\n').next().unwrap_or(tag);
            let column = if is_block {
                lines.get(line).and_then(|l| l.find(tag))
            } else {
                after = after.max((block, 0));
                let found = lines.iter().enumerate().skip(after.0).find_map(|(i, l)| {
                    let from = if i == after.0 { after.1 } else { 0 };
                    Some((i, from + l.get(from..)?.find(tag)?))
                });
                found.map(|(i, column)| {
                    line = i;
                    after = (i, column + tag.len());
                    column
                })
            };
            let Some(column) = column else {
                continue;
            };
            let has = |a: &str| attributes.contains(&format!("{a}="));
            let section = match name {
                "summary" if details => continue,
                "param" | "typeparam" if has("name") => true,
                "exception" | "permission" if has("cref") => true,
                "see" | "seealso" if has("cref") || has("langword") || has("href") => false,
                "paramref" | "typeparamref" if has("name") => false,
                n if SECTIONS.contains(&n) && source.contains(&format!("</{n}>")) => true,
                _ => continue,
            };
            if !section || blank(&lines[line][..column]) {
                return Some((line, column..column + tag.len()));
            }
        }
    }
    None
}

/// The name of the opening tag after its `<`, and what is up to its `>`.
fn open_tag(rest: &str) -> Option<(&str, &str)> {
    let name = rest
        .find(|c: char| !c.is_ascii_alphanumeric())
        .filter(|&n| n > 0)?;
    let end = name + rest[name..].find('>')?;
    Some((&rest[..name], &rest[name..end]))
}

fn blank(s: &str) -> bool {
    s.chars().all(|c| matches!(c, ' ' | '\t'))
}

fn trim(s: &str) -> &str {
    s.trim_matches([' ', '\t'])
}

/// A comment with XML tags as lines of Markdown. `None` when it is not well formed, uses a tag
/// without a counterpart in Markdown, or is already in part in the form of Markdown: there is no
/// single way to convert it.
pub fn convert(lines: &[&str]) -> Option<Vec<String>> {
    let source = lines.join("\n");
    let mut parser = Parser {
        rest: &source,
        depth: 0,
    };
    let nodes = parser.nodes(None)?;
    let mut out = Sections::default();
    let mut loose: Vec<&Node> = Vec::new();
    for node in &nodes {
        let Node::Element {
            name,
            attributes,
            children,
        } = node
        else {
            loose.push(node);
            continue;
        };
        if !matches!(
            name.as_str(),
            "summary"
                | "remarks"
                | "value"
                | "param"
                | "typeparam"
                | "returns"
                | "exception"
                | "example"
                | "seealso"
        ) {
            loose.push(node);
            continue;
        }
        out.flush(&mut loose)?;
        if name == "seealso" {
            out.see_also
                .push(format!("- {}", see(attributes, children)?));
            continue;
        }
        let text = blocks(children, true)?;
        match name.as_str() {
            "param" | "typeparam" => {
                out.parameters += 1;
                let head = code(named(attributes, "name")?)?;
                item(&mut out.parameter_lines, &head, &text);
            }
            "exception" => {
                out.exceptions += 1;
                let head = code(&reference(named(attributes, "cref")?))?;
                item(&mut out.raises, &head, &text);
            }
            "returns" => out.returns.extend(text),
            "example" => out.examples.extend(text),
            _ => out.body.extend(text),
        }
    }
    out.flush(&mut loose)?;
    if [&out.body, &out.returns, &out.examples]
        .into_iter()
        .any(|b| adjacent_lists(b))
    {
        return None;
    }
    let lines = out.lines();
    // The conversion must read back as the parts it was made from
    let shown: Vec<&str> = lines.iter().map(String::as_str).collect();
    if lines.is_empty() || find(&shown).is_some() {
        return None;
    }
    let read = super::comment::Comment::parse(&super::Comment {
        lines: lines
            .iter()
            .map(|l| super::CommentLine {
                text: l.clone(),
                range: Default::default(),
                place: super::Place {
                    file: crate::source::FileId(0),
                    line: 0,
                },
            })
            .collect(),
    });
    let named = |items: &[super::comment::Item]| items.iter().filter(|i| i.name.is_some()).count();
    (named(&read.parameters) == out.parameters && named(&read.raises) == out.exceptions)
        .then_some(lines)
}

/// The parts of the Markdown made.
#[derive(Default)]
struct Sections {
    body: Vec<Block>,
    parameter_lines: Vec<String>,
    parameters: usize,
    returns: Vec<Block>,
    raises: Vec<String>,
    exceptions: usize,
    examples: Vec<Block>,
    see_also: Vec<String>,
}

impl Sections {
    /// Adds the text outside the elements of the sections to the body.
    fn flush(&mut self, loose: &mut Vec<&Node>) -> Option<()> {
        self.body.extend(loose_blocks(loose)?);
        Some(())
    }

    fn lines(&self) -> Vec<String> {
        let mut out = join(&self.body);
        let mut section = |title: &str, lines: Vec<String>| {
            if lines.is_empty() {
                return;
            }
            if !out.is_empty() {
                out.push(String::new());
            }
            out.push(format!("# {title}"));
            out.extend(lines);
        };
        section("Parameters", self.parameter_lines.clone());
        section("Returns", join(&self.returns));
        section("Raises", self.raises.clone());
        section("Examples", join(&self.examples));
        section("See Also", self.see_also.clone());
        out
    }
}

/// The lines of a paragraph, a code block or a list.
type Block = Vec<String>;

fn join(blocks: &[Block]) -> Vec<String> {
    let mut out = Vec::new();
    for b in blocks {
        if !out.is_empty() {
            out.push(String::new());
        }
        out.extend(b.iter().cloned());
    }
    out
}

/// Whether two lists follow each other: Markdown would read them as one.
fn adjacent_lists(blocks: &[Block]) -> bool {
    let is_list = |b: &Block| ["- ", "1. "].iter().any(|m| b[0].starts_with(m));
    blocks.windows(2).any(|w| is_list(&w[0]) && is_list(&w[1]))
}

/// Whether `line` starts a code block or a list, which cannot follow text on its line. A
/// paragraph never starts so ([`escape_start`]).
fn is_container(line: &str) -> bool {
    ["```", "- ", "1. "].iter().any(|m| line.starts_with(m))
}

/// Adds the item `` - `X`: text `` to a list.
fn item(out: &mut Vec<String>, head: &str, blocks: &[Block]) {
    let mut lines = join(blocks).into_iter();
    match lines.next() {
        None => out.push(format!("- {head}")),
        // A code block or a list goes under the name
        Some(first) if is_container(&first) => {
            out.push(format!("- {head}:"));
            out.push(String::new());
            out.push(indented(&first, 2));
        }
        Some(first) => out.push(format!("- {head}: {first}")),
    }
    out.extend(lines.map(|l| indented(&l, 2)));
}

fn indented(line: &str, by: usize) -> String {
    if line.is_empty() {
        String::new()
    } else {
        format!("{:by$}{line}", "")
    }
}

/// The text outside the elements of the sections: Markdown already, except for the elements.
fn loose_blocks(nodes: &mut Vec<&Node>) -> Option<Vec<Block>> {
    let nodes = std::mem::take(nodes);
    let mut w = Writer::new(false);
    w.nodes(nodes.iter().copied())?;
    w.end_paragraph()?;
    Some(w.blocks)
}

fn blocks(nodes: &[Node], escape: bool) -> Option<Vec<Block>> {
    let mut w = Writer::new(escape);
    w.nodes(nodes.iter())?;
    w.end_paragraph()?;
    (!adjacent_lists(&w.blocks)).then_some(w.blocks)
}

struct Writer {
    blocks: Vec<Block>,
    /// The paragraphs being written.
    text: String,
    /// Whether the text is that of XML, not Markdown.
    escape: bool,
    /// Whether `text` ends with what an element was converted to.
    made: bool,
}

/// Whether `text` ends inside a code span of its last paragraph.
fn in_code_span(text: &str) -> bool {
    let paragraph = text.rsplit("\n\n").next().unwrap_or(text);
    let mut open = None;
    let mut rest = paragraph;
    while let Some(at) = rest.find('`') {
        rest = &rest[at..];
        let run = rest.len() - rest.trim_start_matches('`').len();
        match open {
            None => open = Some(run),
            Some(n) if n == run => open = None,
            Some(_) => {}
        }
        rest = &rest[run..];
    }
    open.is_some()
}

impl Writer {
    fn new(escape: bool) -> Writer {
        Writer {
            blocks: Vec::new(),
            text: String::new(),
            escape,
            made: false,
        }
    }

    fn nodes<'a>(&mut self, nodes: impl Iterator<Item = &'a Node>) -> Option<()> {
        let mut nodes = nodes.peekable();
        while let Some(node) = nodes.next() {
            let (name, attributes, children) = match node {
                Node::Text(t) if self.escape => {
                    escape(&decode(t), nodes.peek().is_some(), &mut self.text);
                    continue;
                }
                Node::Text(t) => {
                    // Joined to a code span or an emphasis made here
                    if self.made && t.starts_with(['`', '*']) {
                        return None;
                    }
                    self.made = false;
                    self.text.push_str(t);
                    continue;
                }
                Node::Element {
                    name,
                    attributes,
                    children,
                } => (name.as_str(), attributes, children),
            };
            // A tag inside a code span of the Markdown is text
            if !self.escape && in_code_span(&self.text) {
                return None;
            }
            let start = self.text.len();
            match name {
                "para" => {
                    self.end_paragraph()?;
                    self.nodes(children.iter())?;
                    self.end_paragraph()?;
                }
                "code" => {
                    self.end_paragraph()?;
                    self.blocks.push(code_block(&plain(children)?)?);
                }
                "list" => {
                    self.end_paragraph()?;
                    self.blocks.push(list(attributes, children)?);
                }
                "c" => {
                    let text = plain(children)?;
                    let words: Vec<&str> = text.split_ascii_whitespace().collect();
                    self.text.push_str(&code(&words.join(" "))?);
                }
                "see" | "seealso" => self.text.push_str(&see(attributes, children)?),
                "paramref" | "typeparamref" if children.is_empty() => {
                    self.text.push_str(&code(named(attributes, "name")?)?);
                }
                "b" | "strong" | "i" | "em" => {
                    let text = plain(children)?;
                    // Marks next to a space or a punctuation character may not be emphasis
                    let word = |c: Option<char>| c.is_some_and(char::is_alphanumeric);
                    if !word(text.chars().next()) || !word(text.chars().last()) {
                        return None;
                    }
                    let mark = if matches!(name, "b" | "strong") {
                        "**"
                    } else {
                        "*"
                    };
                    let before = self.text.chars().last();
                    let after = match nodes.peek() {
                        Some(Node::Text(t)) => t.chars().next(),
                        _ => None,
                    };
                    if word(before)
                        || before == Some('*')
                        || word(after)
                        || after == Some('*')
                        || text.contains('\n')
                    {
                        return None;
                    }
                    self.text.push_str(mark);
                    escape(&text, true, &mut self.text);
                    self.text.push_str(mark);
                }
                _ => return None,
            }
            // Two code spans side by side would be one
            let (before, made) = self.text.split_at(start.min(self.text.len()));
            if before.ends_with('`') && made.starts_with('`') {
                return None;
            }
            self.made = !made.is_empty();
        }
        Some(())
    }

    /// Ends the paragraphs written: blank lines are between them. `None` when the Markdown
    /// outside the tags has more than paragraphs and lists: its headings would be mixed with those
    /// made here, and a block may not end where the text does.
    fn end_paragraph(&mut self) -> Option<()> {
        let text = std::mem::take(&mut self.text);
        let mut lines: Vec<String> = Vec::new();
        for line in text.split('\n').chain([""]) {
            if blank(line) {
                if lines.is_empty() {
                    continue;
                }
                if !self.escape {
                    let doc = puy_markdown::parse(&lines.join("\n"), &Options::default());
                    if doc.children(doc.root()).any(|id| {
                        matches!(
                            doc.node(id).kind(),
                            NodeKind::Heading { .. } | NodeKind::CodeBlock { .. }
                        )
                    }) {
                        return None;
                    }
                }
                self.blocks.push(std::mem::take(&mut lines));
            } else if self.escape {
                lines.push(escape_start(trim(line)));
            } else {
                lines.push(line.to_string());
            }
        }
        Some(())
    }
}

/// `<see cref="X"/>`, `<see langword="nil"/>` or `<see href="…">text</see>`.
fn see(attributes: &[(String, String)], children: &[Node]) -> Option<String> {
    let text = plain(children)?;
    let text = trim(&text);
    if let Some(url) = named(attributes, "href") {
        if url.contains(['<', '>', '(', ')', ' ', '\n', '\\']) || text.contains(['\n', '[', ']']) {
            return None;
        }
        // Only an address with a scheme is a link on its own
        if text.is_empty() && url.contains("://") {
            return Some(format!("<{url}>"));
        }
        let text = if text.is_empty() { url } else { text };
        if text.contains(['[', ']']) {
            return None;
        }
        let mut out = String::from("[");
        escape(text, true, &mut out);
        let _ = write!(out, "]({url})");
        return Some(out);
    }
    let target = match named(attributes, "langword") {
        Some(word) => word.to_string(),
        None => reference(named(attributes, "cref")?),
    };
    // A text of its own would lose what it refers to
    (text.is_empty() || text == target)
        .then(|| code(&target))
        .flatten()
}

/// The declaration a `cref` names: without the kind before it (`T:TFoo`, `!:TFoo`), `Unit|Name` with a
/// dot, `{T}` for `<T>`.
fn reference(cref: &str) -> String {
    let name = match cref.as_bytes() {
        [k, b':', ..] if k.is_ascii_uppercase() || *k == b'!' => &cref[2..],
        _ => cref,
    };
    trim(name)
        .replace('|', ".")
        .replace('{', "<")
        .replace('}', ">")
}

/// A code span.
fn code(text: &str) -> Option<String> {
    let text = trim(text);
    if text.is_empty() || text.contains(['`', '\n']) {
        return None;
    }
    Some(format!("`{text}`"))
}

/// The code of a `<code>`, which may not compile on its own.
fn code_block(text: &str) -> Option<Block> {
    let mut lines: Vec<&str> = text.split('\n').collect();
    while lines.first().is_some_and(|l| blank(l)) {
        lines.remove(0);
    }
    while lines.last().is_some_and(|l| blank(l)) {
        lines.pop();
    }
    // `//#` would hide the line
    if lines.is_empty()
        || lines
            .iter()
            .any(|l| l.contains("```") || trim(l).starts_with("//#"))
    {
        return None;
    }
    let indent = lines
        .iter()
        .filter(|l| !blank(l))
        .map(|l| l.len() - l.trim_start_matches(' ').len())
        .min()
        .unwrap_or(0);
    let mut out = vec!["```pascal ignore".to_string()];
    out.extend(lines.iter().map(|l| {
        l.get(indent..)
            .unwrap_or("")
            .trim_end_matches([' ', '\t'])
            .to_string()
    }));
    out.push("```".to_string());
    Some(out)
}

/// `<list type="bullet">` or `<list type="number">`.
fn list(attributes: &[(String, String)], children: &[Node]) -> Option<Block> {
    let ordered = match named(attributes, "type") {
        None | Some("bullet") => false,
        Some("number") => true,
        _ => return None,
    };
    let mut out = Vec::new();
    for child in elements(children)? {
        let ("item", _, parts) = child else {
            return None;
        };
        let mark = if ordered {
            format!("{}. ", out.len() + 1)
        } else {
            "- ".to_string()
        };
        // An item holds its text, or a term and a description
        let has_parts = parts.iter().any(
            |p| matches!(p, Node::Element { name, .. } if name == "description" || name == "term"),
        );
        let mut text = Vec::new();
        if has_parts {
            for (name, _, children) in elements(parts)? {
                let part = blocks(children, true)?;
                match (name, text.is_empty()) {
                    ("term", true) | ("description", true) => text = part,
                    ("description", false) => match (text.as_mut_slice(), part.as_slice()) {
                        ([term], [first, ..]) if term.len() == 1 && !is_container(&first[0]) => {
                            term[0] = format!("{}: {}", term[0], first[0]);
                            term.extend(first[1..].iter().cloned());
                            text.extend(part[1..].iter().cloned());
                        }
                        (_, []) => {}
                        _ => return None,
                    },
                    _ => return None,
                }
            }
        } else {
            text = blocks(parts, true)?;
        }
        let [paragraph] = text.as_slice() else {
            return None;
        };
        if is_container(&paragraph[0]) {
            return None;
        }
        // The box of a task
        let task = ["[ ]", "[x]", "[X]"]
            .iter()
            .any(|m| paragraph[0].starts_with(m));
        out.push(
            paragraph
                .iter()
                .enumerate()
                .map(|(i, l)| match i {
                    0 if task => format!("{mark}\\{l}"),
                    0 => format!("{mark}{l}"),
                    _ => indented(l, mark.len()),
                })
                .collect::<Vec<_>>(),
        );
    }
    (!out.is_empty()).then(|| out.concat())
}

type Element<'a> = (&'a str, &'a [(String, String)], &'a [Node]);

/// The elements among `nodes`, if there is only blank text between them.
fn elements(nodes: &[Node]) -> Option<Vec<Element<'_>>> {
    let mut out = Vec::new();
    for n in nodes {
        match n {
            Node::Text(t) if t.trim_ascii().is_empty() => {}
            Node::Text(_) => return None,
            Node::Element {
                name,
                attributes,
                children,
            } => out.push((name.as_str(), attributes.as_slice(), children.as_slice())),
        }
    }
    Some(out)
}

/// The text of `nodes`, if there is no element in them.
fn plain(nodes: &[Node]) -> Option<String> {
    let mut out = String::new();
    for n in nodes {
        match n {
            Node::Text(t) => out.push_str(&decode(t)),
            Node::Element { .. } => return None,
        }
    }
    Some(out)
}

fn named<'a>(attributes: &'a [(String, String)], name: &str) -> Option<&'a str> {
    attributes
        .iter()
        .find(|(n, _)| n == name)
        .map(|(_, v)| v.as_str())
}

/// Writes `text` so that Markdown shows it as it is; `followed`: something else comes right
/// after it. The start of the lines is left to [`escape_start`].
fn escape(text: &str, followed: bool, out: &mut String) {
    let out_empty = out.is_empty();
    let link = text.contains("](") || text.contains("]:");
    let tildes = text.matches('~').count() > 1;
    // A `~` next to something else may pair with one beyond it
    let inner = |at: usize| (at > 0 || out_empty) && (at + 1 < text.len() || !followed);
    let mut before = out.chars().last();
    let mut chars = text.char_indices().peekable();
    while let Some((at, c)) = chars.next() {
        let next = chars.peek().map(|(_, c)| *c);
        let needed = match c {
            // The blanks at the end of a line are removed later
            '\\' => match text[at + 1..]
                .trim_start_matches([' ', '\t'])
                .chars()
                .next()
            {
                None => followed,
                Some('\n') => true,
                Some(_) => next.is_some_and(|n| n.is_ascii_punctuation()),
            },
            '`' | '*' => true,
            '_' => {
                !(before.is_some_and(char::is_alphanumeric)
                    && next.is_some_and(char::is_alphanumeric))
            }
            '<' => next.map_or(followed, |n| {
                n.is_ascii_alphabetic() || matches!(n, '/' | '!' | '?')
            }),
            '&' => is_entity(&text[at..]),
            '[' => link,
            '!' => next.map_or(followed, |n| n == '['),
            '~' => tildes || !inner(at),
            _ => false,
        };
        if needed {
            out.push('\\');
        }
        out.push(c);
        before = Some(c);
    }
}

fn is_entity(text: &str) -> bool {
    entity(text)
        .is_some_and(|(name, _)| name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'#'))
}

/// The name of the entity after the `&` that `text` starts with, and what follows its `;`.
fn entity(text: &str) -> Option<(&str, &str)> {
    // The longest name of HTML has 31 characters
    let end = text.bytes().take(40).position(|b| b == b';')?;
    (end > 1).then(|| (&text[1..end], &text[end + 1..]))
}

/// Escapes what would make a line of a paragraph a heading, a quote, an item or a rule.
fn escape_start(line: &str) -> String {
    let marker = |rest: &str| rest.is_empty() || rest.starts_with([' ', '\t']);
    let digits = line.len() - line.trim_start_matches(|c: char| c.is_ascii_digit()).len();
    let after = &line[digits..];
    if digits > 0 {
        if after.starts_with(['.', ')']) && marker(&after[1..]) {
            return format!("{}\\{after}", &line[..digits]);
        }
        return line.to_string();
    }
    let special = line.starts_with('>')
        || (line.starts_with('#') && marker(line.trim_start_matches('#')))
        || (line.starts_with(['-', '+']) && marker(&line[1..]))
        || line.chars().all(|c| c == '=')
        || (line.contains('-')
            && line
                .chars()
                .all(|c| matches!(c, '-' | ':' | '|' | ' ' | '\t')));
    if special {
        format!("\\{line}")
    } else {
        line.to_string()
    }
}

/// The text with the entities of XML decoded.
fn decode(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let decoded = entity(rest).and_then(|(name, after)| {
            let c = match name {
                "lt" => '<',
                "gt" => '>',
                "amp" => '&',
                "quot" => '"',
                "apos" => '\'',
                _ => {
                    let number = name.strip_prefix('#')?;
                    let code = match number.strip_prefix(['x', 'X']) {
                        Some(hex) => u32::from_str_radix(hex, 16).ok()?,
                        None => number.parse().ok()?,
                    };
                    char::from_u32(code).filter(|c| !c.is_control())?
                }
            };
            Some((c, after))
        });
        match decoded {
            Some((c, after)) => {
                out.push(c);
                rest = after;
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// XML: an element, or the text between two of them as written.
enum Node {
    Text(String),
    Element {
        name: String,
        attributes: Vec<(String, String)>,
        children: Vec<Node>,
    },
}

struct Parser<'a> {
    rest: &'a str,
    depth: usize,
}

impl Parser<'_> {
    /// The nodes up to the closing tag of `inside`, or to the end. `None` when they are not
    /// well formed.
    fn nodes(&mut self, inside: Option<&str>) -> Option<Vec<Node>> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return None;
        }
        let mut out = Vec::new();
        let mut text = String::new();
        loop {
            let Some(at) = self.rest.find('<') else {
                if inside.is_some() {
                    return None;
                }
                text.push_str(self.rest);
                self.rest = "";
                push_text(&mut out, text);
                break;
            };
            text.push_str(&self.rest[..at]);
            self.rest = &self.rest[at + 1..];
            if let Some(closing) = self.rest.strip_prefix('/') {
                let (name, rest) = closing.split_once('>')?;
                if inside != Some(name.trim_ascii_end()) {
                    return None;
                }
                self.rest = rest;
                push_text(&mut out, text);
                break;
            }
            if !self.rest.starts_with(|c: char| c.is_ascii_alphabetic()) {
                // `a < b`; comments and the like have no counterpart
                if self.rest.starts_with(['!', '?']) {
                    return None;
                }
                text.push('<');
                continue;
            }
            push_text(&mut out, std::mem::take(&mut text));
            out.push(self.element()?);
        }
        self.depth -= 1;
        Some(out)
    }

    /// The element after its `<`.
    fn element(&mut self) -> Option<Node> {
        let end = self
            .rest
            .find(|c: char| !c.is_ascii_alphanumeric())
            .unwrap_or(self.rest.len());
        let name = self.rest[..end].to_string();
        self.rest = &self.rest[end..];
        let mut attributes = Vec::new();
        loop {
            self.rest = self.rest.trim_ascii_start();
            if let Some(rest) = self.rest.strip_prefix("/>") {
                self.rest = rest;
                return Some(Node::Element {
                    name,
                    attributes,
                    children: Vec::new(),
                });
            }
            if let Some(rest) = self.rest.strip_prefix('>') {
                self.rest = rest;
                break;
            }
            let (key, rest) = self.rest.split_once('=')?;
            let key = key.trim_ascii_end();
            if key.is_empty() || !key.bytes().all(|b| b.is_ascii_alphanumeric()) {
                return None;
            }
            let rest = rest.trim_ascii_start();
            let quote = rest.chars().next().filter(|c| matches!(c, '"' | '\''))?;
            let (value, rest) = rest[1..].split_once(quote)?;
            attributes.push((key.to_string(), decode(value)));
            self.rest = rest;
        }
        let children = self.nodes(Some(&name))?;
        Some(Node::Element {
            name,
            attributes,
            children,
        })
    }
}

fn push_text(out: &mut Vec<Node>, text: String) {
    if !text.is_empty() {
        out.push(Node::Text(text));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(source: &str) -> Option<(usize, std::ops::Range<usize>)> {
        find(&source.split('\n').collect::<Vec<_>>())
    }

    fn converted(source: &str) -> Option<String> {
        Some(convert(&source.split('\n').collect::<Vec<_>>())?.join("\n"))
    }

    // Only the tags of the XML form count, where Markdown reads them as HTML.
    #[test]
    fn finds_xml_tags() {
        for (source, expected) in [
            ("<summary>\nx\n</summary>", Some((0, 0..9))),
            ("x\n\n  <returns>y</returns>", Some((2, 2..11))),
            ("<param name=\"X\">y</param>", Some((0, 0..16))),
            ("See <see cref=\"TFoo\"/>.", Some((0, 4..22))),
            ("`<summary>` is a tag", None),
            ("```xml\n<summary>x</summary>\n```", None),
            ("<details>\n<summary>x</summary>\ny\n</details>", None),
            ("A `TList<T>` or a TList<T>.", None),
            ("Sets `key=value` to <value>.", None),
            ("The line `<returns>` or <returns>x</returns>", None),
            ("a < b", None),
            (
                "<b>x</b> `<see cref=\"A\"/>` <see cref=\"B\"/>",
                Some((0, 27..42)),
            ),
        ] {
            assert_eq!(found(source), expected, "{source}");
        }
    }

    // Text that Markdown would read as marks shows the same after the conversion.
    #[test]
    fn text_shows_as_written() {
        for text in [
            "a * b * c",
            "_x_ and foo_bar",
            "# no heading",
            "- no item",
            "+ no item",
            "12. no item",
            "=====",
            "> no quote",
            "[a](b) and [c]: d",
            "![a](b)",
            "C:\\dir\\*.pas \\",
            "~~a~~",
            "`code`",
            "a\n---",
            "a | b\n--|--",
            "a | b\n--\t|--",
            "C:\\  \nb",
        ] {
            let out = converted(&format!("<summary>{text}</summary>")).expect(text);
            let html = puy_markdown::to_html(&out, &Options::default());
            let text = text.replace("  \n", "\n");
            let shown = html
                .replace("&gt;", ">")
                .replace("&lt;", "<")
                .replace("&amp;", "&");
            assert_eq!(shown, format!("<p>{text}</p>\n"), "{out}");
        }
        assert_eq!(
            converted("<summary>TList&lt;T&gt;, &amp;amp; and a &lt; b</summary>").as_deref(),
            Some("TList\\<T>, \\&amp; and a < b")
        );
    }

    // What has no single counterpart in Markdown is not converted.
    #[test]
    fn leaves_what_has_no_counterpart() {
        for source in [
            "<summary>x",
            "<summary>x</remarks>",
            "<summary><table>x</table></summary>",
            "<summary></summary>",
            "<summary>x</summary>\n# Returns\ny",
            "<summary><see cref=\"X\">the other</see></summary>",
            "<param>x</param><summary>y</summary>",
            "<summary><!-- x --></summary>",
            "<summary><list type=\"table\"><item>x</item></list></summary>",
            "<summary><c>A</c><c>B</c></summary>",
            "<summary><b>a</b><b>b</b></summary>",
            "<summary>x</summary>\n`<see cref=\"X\"/>`",
            "<summary>x</summary>\nReturns\n=======\ny",
            "<summary>x</summary>\n    y",
            "<list><item><term>x</term><description><code>y</code></description></item></list>",
            "<summary><list><item>x</item></list><list><item>y</item></list></summary>",
        ] {
            assert_eq!(converted(source), None, "{source}");
        }
    }

    // Elements next to text, and text that would be a mark only in its place.
    #[test]
    fn converts_elements_in_their_place() {
        for (source, expected) in [
            ("<summary>~<b>w</b>~</summary>", "\\~**w**\\~"),
            ("<summary>~100</summary>", "~100"),
            ("<summary>　値は<c>x</c>。</summary>", "　値は`x`。"),
            (
                "<summary><see href=\"readme\"/></summary>",
                "[readme](readme)",
            ),
            (
                "<summary><see href=\"https://example.com/\"/></summary>",
                "<https://example.com/>",
            ),
            (
                "<summary><list><item>[x] y</item></list></summary>",
                "- \\[x] y",
            ),
            (
                "Text with a break  \nand <c>code</c>.",
                "Text with a break  \nand `code`.",
            ),
        ] {
            assert_eq!(converted(source).as_deref(), Some(expected), "{source}");
        }
    }

    // The nesting has a limit, so that a comment cannot exhaust the stack.
    #[test]
    fn deep_nesting_is_not_converted() {
        let source = format!(
            "<summary>{}x{}</summary>",
            "<para>".repeat(10_000),
            "</para>".repeat(10_000)
        );
        assert_eq!(converted(&source), None);
    }
}
