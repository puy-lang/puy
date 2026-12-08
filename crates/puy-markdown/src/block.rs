//! The first phase: the block structure, line by line (CommonMark's appendix, "Phase 1").
//!
//! Each line first walks the open blocks from the document down and checks whether the line
//! continues each of them; then it looks for the starts of new blocks in the last block that
//! matched; then it adds the rest of the line to the deepest open block, lazily to an open
//! paragraph when nothing else matched.

use std::borrow::Cow;
use std::collections::HashMap;

use crate::Options;
use crate::gfm::{delimiter_row, has_unescaped_pipe, split_row, task_marker};
use crate::scan::{
    is_space_or_tab, normalize_label, scan_closing_tag, scan_link_label, scan_open_tag,
    scan_plain_destination, scan_pointy_destination, scan_title, skip_ws_one_newline, unescape,
};
use crate::tree::{Alignment, Document, ListKind, NodeId, NodeKind};

/// The smallest number of empty cells that may be added to short table rows (3.6).
const MIN_PADDING_BUDGET: usize = 64 * 1024;

/// A link reference definition.
pub(crate) struct LinkRef {
    pub(crate) url: String,
    pub(crate) title: String,
}

/// The result of the first phase: the blocks, the definitions and the raw text of each
/// paragraph and heading, for the second phase.
pub(crate) struct Blocks {
    pub(crate) doc: Document,
    pub(crate) refs: HashMap<String, LinkRef>,
    pub(crate) inline_text: Vec<(NodeId, String)>,
}

/// The parser state of a block while it is open, and what is needed to close it.
#[derive(Default)]
struct BlockData {
    open: bool,
    /// The raw lines of a paragraph, heading, code block or HTML block.
    content: String,
    start_line: u32,
    /// The last line that belongs to the block (blank lines belong only to the blocks that
    /// take them; see `touch`).
    end_line: u32,
    /// The number of block quotes and list items from the document down to this block.
    depth: usize,
    /// List items: the columns of indentation before the marker and from the marker to the content.
    marker_offset: usize,
    padding: usize,
    /// Fenced code blocks: the fence character and length and the indentation of the fence.
    fence_char: u8,
    fence_len: usize,
    fence_offset: usize,
    /// HTML blocks: the kind (1 to 7) of start condition.
    html_kind: u8,
    /// A paragraph that held only link reference definitions.
    only_definitions: bool,
}

enum Continuation {
    Matched,
    NotMatched,
    /// The line closed the block (a closing code fence) and nothing else is left on it.
    LineDone,
}

struct Parser<'a> {
    doc: Document,
    data: Vec<BlockData>,
    refs: HashMap<String, LinkRef>,
    inline_text: Vec<(NodeId, String)>,
    max_nesting: usize,
    gfm: bool,
    /// How many more empty cells may be added to table rows with fewer cells than the
    /// header: the larger of the input length and [`MIN_PADDING_BUDGET`], so that the output
    /// stays proportional to the input. Rows after it is spent are written short.
    padding_budget: usize,

    line: &'a str,
    line_no: u32,
    /// The byte position in the line and the column (tabs advance to the next multiple of 4).
    offset: usize,
    column: usize,
    /// The tab at `offset` is partly consumed: `column` is inside it.
    partial_tab: bool,
    next_nonspace: usize,
    next_nonspace_column: usize,
    indent: usize,
    blank: bool,
    /// The whole line has been used by a block start (heading, fence, thematic break).
    line_done: bool,

    tip: NodeId,
    old_tip: NodeId,
    last_matched: NodeId,
    all_closed: bool,
}

pub(crate) fn parse_blocks(source: &str, options: &Options) -> Blocks {
    // U+0000 is replaced by U+FFFD (CommonMark "Insecure characters").
    let text: Cow<str> = if source.contains('\0') {
        Cow::Owned(source.replace('\0', "\u{fffd}"))
    } else {
        Cow::Borrowed(source)
    };
    let doc = Document::new();
    let root = doc.root();
    let mut parser = Parser {
        doc,
        data: Vec::new(),
        refs: HashMap::new(),
        inline_text: Vec::new(),
        max_nesting: options.nesting_limit(),
        gfm: options.gfm,
        padding_budget: source.len().max(MIN_PADDING_BUDGET),
        line: "",
        line_no: 0,
        offset: 0,
        column: 0,
        partial_tab: false,
        next_nonspace: 0,
        next_nonspace_column: 0,
        indent: 0,
        blank: false,
        line_done: false,
        tip: root,
        old_tip: root,
        last_matched: root,
        all_closed: true,
    };
    parser.data.push(BlockData {
        open: true,
        start_line: 1,
        end_line: 1,
        ..BlockData::default()
    });
    let text: &str = &text;
    let bytes = text.as_bytes();
    let mut start = 0;
    while start < bytes.len() {
        let mut end = start;
        while end < bytes.len() && bytes[end] != b'\n' && bytes[end] != b'\r' {
            end += 1;
        }
        parser.incorporate_line(&text[start..end]);
        if end < bytes.len() && bytes[end] == b'\r' && bytes.get(end + 1) == Some(&b'\n') {
            end += 1;
        }
        start = end + 1;
    }
    while parser.tip != root {
        let tip = parser.tip;
        parser.finalize(tip);
    }
    parser.finalize(root);
    for (index, data) in parser.data.iter().enumerate() {
        if data.only_definitions {
            parser.doc.detach(NodeId::from_index(index));
        }
    }
    Blocks {
        doc: parser.doc,
        refs: parser.refs,
        inline_text: parser.inline_text,
    }
}

fn can_contain(parent: &NodeKind, child: &NodeKind) -> bool {
    match parent {
        NodeKind::Document | NodeKind::BlockQuote | NodeKind::Item => {
            !matches!(child, NodeKind::Item)
        }
        NodeKind::List { .. } => matches!(child, NodeKind::Item),
        _ => false,
    }
}

/// The tag names of the HTML blocks of kind 6.
const BLOCK_TAGS: &[&str] = &[
    "address",
    "article",
    "aside",
    "base",
    "basefont",
    "blockquote",
    "body",
    "caption",
    "center",
    "col",
    "colgroup",
    "dd",
    "details",
    "dialog",
    "dir",
    "div",
    "dl",
    "dt",
    "fieldset",
    "figcaption",
    "figure",
    "footer",
    "form",
    "frame",
    "frameset",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "head",
    "header",
    "hr",
    "html",
    "iframe",
    "legend",
    "li",
    "link",
    "main",
    "menu",
    "menuitem",
    "nav",
    "noframes",
    "ol",
    "optgroup",
    "option",
    "p",
    "param",
    "search",
    "section",
    "summary",
    "table",
    "tbody",
    "td",
    "tfoot",
    "th",
    "thead",
    "title",
    "tr",
    "track",
    "ul",
];

/// The tag names of the HTML blocks of kind 1.
const RAW_TAGS: &[&str] = &["pre", "script", "style", "textarea"];

fn starts_with_ci(s: &str, prefix: &str) -> bool {
    s.len() >= prefix.len() && s.as_bytes()[..prefix.len()].eq_ignore_ascii_case(prefix.as_bytes())
}

/// The kind (1 to 7) of HTML block that `rest` (the line from its first non-space
/// character) starts, if any.
fn html_block_start(rest: &str, can_interrupt_paragraph: bool) -> Option<u8> {
    let b = rest.as_bytes();
    if b.first() != Some(&b'<') {
        return None;
    }
    let ends_name = |i: usize| matches!(b.get(i), None | Some(b' ' | b'\t' | b'>'));
    for tag in RAW_TAGS {
        if starts_with_ci(&rest[1..], tag) && ends_name(1 + tag.len()) {
            return Some(1);
        }
    }
    if rest.starts_with("<!--") {
        return Some(2);
    }
    if rest.starts_with("<?") {
        return Some(3);
    }
    if rest.starts_with("<![CDATA[") {
        return Some(5);
    }
    if rest.starts_with("<!") && b.get(2).is_some_and(u8::is_ascii_alphabetic) {
        return Some(4);
    }
    let name_start = if b.get(1) == Some(&b'/') { 2 } else { 1 };
    let mut name_end = name_start;
    while name_end < b.len() && b[name_end].is_ascii_alphanumeric() {
        name_end += 1;
    }
    let name = &rest[name_start..name_end];
    if BLOCK_TAGS.iter().any(|tag| tag.eq_ignore_ascii_case(name))
        && (ends_name(name_end) || rest[name_end..].starts_with("/>"))
    {
        return Some(6);
    }
    if can_interrupt_paragraph {
        let end = if name_start == 2 {
            scan_closing_tag(rest, 0)
        } else {
            scan_open_tag(rest, 0)
                .filter(|_| !RAW_TAGS.iter().any(|tag| tag.eq_ignore_ascii_case(name)))
        };
        if let Some(end) = end
            && rest[end..].bytes().all(is_space_or_tab)
        {
            return Some(7);
        }
    }
    None
}

/// Whether `line` meets the end condition of an HTML block of kind 1 to 5.
fn html_block_ends(kind: u8, line: &str) -> bool {
    match kind {
        1 => {
            let lower = line.to_ascii_lowercase();
            RAW_TAGS
                .iter()
                .any(|tag| lower.contains(&format!("</{tag}>")))
        }
        2 => line.contains("-->"),
        3 => line.contains("?>"),
        4 => line.contains('>'),
        5 => line.contains("]]>"),
        _ => false,
    }
}

/// Reads the link reference definitions at the start of a paragraph's text into `refs`
/// (the first definition of a label wins). Returns the length of the text they take.
fn parse_reference_defs(s: &str, refs: &mut HashMap<String, LinkRef>) -> usize {
    let mut pos = 0;
    while let Some(end) = parse_reference_def(s, pos, refs) {
        pos = end;
    }
    pos
}

fn parse_reference_def(s: &str, pos: usize, refs: &mut HashMap<String, LinkRef>) -> Option<usize> {
    let b = s.as_bytes();
    if b.get(pos) != Some(&b'[') {
        return None;
    }
    let label_end = scan_link_label(s, pos)?;
    if b.get(label_end) != Some(&b':') {
        return None;
    }
    let label = normalize_label(&s[pos + 1..label_end - 1]);
    if label.is_empty() {
        return None;
    }
    let i = skip_ws_one_newline(s, label_end + 1);
    let dest = if b.get(i) == Some(&b'<') {
        scan_pointy_destination(s, i)?
    } else {
        scan_plain_destination(s, i)?
    };
    let line_end = |mut k: usize| {
        while k < b.len() && is_space_or_tab(b[k]) {
            k += 1;
        }
        match b.get(k) {
            None => Some(k),
            Some(b'\n') => Some(k + 1),
            Some(_) => None,
        }
    };
    let mut title = None;
    let mut end = None;
    let j = skip_ws_one_newline(s, dest.end);
    if j > dest.end
        && let Some((raw, title_end)) = scan_title(s, j)
        && let Some(k) = line_end(title_end)
    {
        title = Some(raw);
        end = Some(k);
    }
    let end = match end {
        Some(end) => end,
        None => line_end(dest.end)?,
    };
    refs.entry(label).or_insert_with(|| LinkRef {
        url: unescape(dest.raw),
        title: title.map(unescape).unwrap_or_default(),
    });
    Some(end)
}

impl<'a> Parser<'a> {
    fn kind(&self, id: NodeId) -> &NodeKind {
        self.doc.kind(id)
    }

    fn data(&self, id: NodeId) -> &BlockData {
        &self.data[id.index()]
    }

    fn data_mut(&mut self, id: NodeId) -> &mut BlockData {
        &mut self.data[id.index()]
    }

    fn parent(&self, id: NodeId) -> NodeId {
        self.doc
            .node(id)
            .parent()
            .expect("only the document has no parent")
    }

    fn is_paragraph(&self, id: NodeId) -> bool {
        matches!(self.kind(id), NodeKind::Paragraph)
    }

    fn byte(&self, i: usize) -> Option<u8> {
        self.line.as_bytes().get(i).copied()
    }

    fn find_next_nonspace(&mut self) {
        let b = self.line.as_bytes();
        let mut i = self.offset;
        let mut col = self.column;
        while i < b.len() {
            match b[i] {
                b' ' => col += 1,
                b'\t' => col += 4 - col % 4,
                _ => break,
            }
            i += 1;
        }
        self.next_nonspace = i;
        self.next_nonspace_column = col;
        self.indent = col - self.column;
        self.blank = i == b.len();
    }

    /// Advances by `count` columns (a tab may be consumed in part) or, with `columns` false,
    /// by `count` bytes.
    fn advance(&mut self, mut count: usize, columns: bool) {
        let b = self.line.as_bytes();
        while count > 0 && self.offset < b.len() {
            if b[self.offset] == b'\t' {
                let to_tab = 4 - self.column % 4;
                if columns {
                    self.partial_tab = to_tab > count;
                    let step = to_tab.min(count);
                    self.column += step;
                    if !self.partial_tab {
                        self.offset += 1;
                    }
                    count -= step;
                } else {
                    self.partial_tab = false;
                    self.column += to_tab;
                    self.offset += 1;
                    count -= 1;
                }
            } else {
                self.partial_tab = false;
                self.offset += 1;
                self.column += 1;
                count -= 1;
            }
        }
    }

    fn advance_to_next_nonspace(&mut self) {
        self.offset = self.next_nonspace;
        self.column = self.next_nonspace_column;
        self.partial_tab = false;
    }

    /// The column (from 1, in characters) of a byte position of the current line.
    fn char_column(&self, offset: usize) -> u32 {
        u32::try_from(self.line[..offset].chars().count() + 1).unwrap_or(u32::MAX)
    }

    fn incorporate_line(&mut self, line: &'a str) {
        self.line = line;
        self.line_no += 1;
        self.offset = 0;
        self.column = 0;
        self.partial_tab = false;
        self.line_done = false;
        self.old_tip = self.tip;

        // 1. Which open blocks does the line continue?
        let mut container = self.doc.root();
        while let Some(last) = self.doc.node(container).last_child() {
            if !self.data(last).open {
                break;
            }
            self.find_next_nonspace();
            match self.continue_block(last) {
                Continuation::Matched => container = last,
                Continuation::NotMatched => break,
                Continuation::LineDone => {
                    self.touch(last);
                    return;
                }
            }
        }
        self.all_closed = container == self.old_tip;
        self.last_matched = container;

        // 2. New block starts in the last matched block.
        let mut started = false;
        if !matches!(
            self.kind(container),
            NodeKind::CodeBlock { .. } | NodeKind::HtmlBlock { .. }
        ) {
            loop {
                self.find_next_nonspace();
                if self.indent < 4
                    && !matches!(
                        self.byte(self.next_nonspace),
                        Some(
                            b'>' | b'#'
                                | b'`'
                                | b'~'
                                | b'<'
                                | b'='
                                | b'-'
                                | b'_'
                                | b'*'
                                | b'+'
                                | b'0'..=b'9' | b'|' | b':'
                        )
                    )
                {
                    self.advance_to_next_nonspace();
                    break;
                }
                match self.try_start(container) {
                    Some((block, leaf)) => {
                        container = block;
                        started = true;
                        if leaf {
                            break;
                        }
                    }
                    None => {
                        self.advance_to_next_nonspace();
                        break;
                    }
                }
            }
        }

        // 3. The rest of the line.
        if !self.all_closed && !self.blank && !started && self.is_paragraph(self.tip) {
            // A lazy continuation line.
            let tip = self.tip;
            self.add_line(tip);
            self.touch(tip);
            return;
        }
        self.close_unmatched();
        if self.line_done {
            self.touch(container);
            return;
        }
        match self.kind(container) {
            NodeKind::CodeBlock { fenced, .. } => {
                let fenced = *fenced;
                self.add_line(container);
                if !self.blank || fenced {
                    self.touch(container);
                }
            }
            NodeKind::HtmlBlock { .. } => {
                let start = self.offset;
                self.add_line(container);
                self.touch(container);
                let kind = self.data(container).html_kind;
                if html_block_ends(kind, &self.line[start..]) {
                    self.finalize(container);
                }
            }
            NodeKind::Paragraph => {
                self.add_line(container);
                self.touch(container);
            }
            NodeKind::Table { .. } => {
                let row = &self.line[self.offset.min(self.line.len())..];
                self.add_table_row(container, row, false);
                self.touch(container);
            }
            _ => {
                if !self.blank {
                    self.advance_to_next_nonspace();
                    let column = self.char_column(self.offset);
                    let para = self.add_child(container, NodeKind::Paragraph, column);
                    self.add_line(para);
                    self.touch(para);
                } else {
                    // A blank line belongs to the blocks whose markers are on it.
                    let mut block = container;
                    loop {
                        let data = self.data(block);
                        if matches!(self.kind(block), NodeKind::BlockQuote)
                            || data.start_line == self.line_no
                        {
                            self.touch(block);
                            break;
                        }
                        if block == self.doc.root() {
                            break;
                        }
                        block = self.parent(block);
                    }
                }
            }
        }
    }

    /// Records that the current line belongs to `block` and the blocks that contain it.
    fn touch(&mut self, block: NodeId) {
        let mut cur = Some(block);
        while let Some(id) = cur {
            self.data_mut(id).end_line = self.line_no;
            cur = self.doc.node(id).parent();
        }
    }

    fn continue_block(&mut self, block: NodeId) -> Continuation {
        match self.kind(block) {
            NodeKind::BlockQuote => {
                if self.indent <= 3 && self.byte(self.next_nonspace) == Some(b'>') {
                    self.advance_to_next_nonspace();
                    self.advance(1, false);
                    if self.byte(self.offset).is_some_and(is_space_or_tab) {
                        self.advance(1, true);
                    }
                    Continuation::Matched
                } else {
                    Continuation::NotMatched
                }
            }
            NodeKind::Item => {
                let data = self.data(block);
                let needed = data.marker_offset + data.padding;
                if self.blank {
                    if self.doc.node(block).first_child().is_none() {
                        // An item can begin with at most one blank line.
                        return Continuation::NotMatched;
                    }
                    self.advance_to_next_nonspace();
                    Continuation::Matched
                } else if self.indent >= needed {
                    self.advance(needed, true);
                    Continuation::Matched
                } else {
                    Continuation::NotMatched
                }
            }
            NodeKind::CodeBlock { fenced: true, .. } => {
                let data = self.data(block);
                let (fence_char, fence_len, fence_offset) =
                    (data.fence_char, data.fence_len, data.fence_offset);
                if self.indent <= 3 && self.byte(self.next_nonspace) == Some(fence_char) {
                    let rest = &self.line.as_bytes()[self.next_nonspace..];
                    let run = rest.iter().take_while(|&&c| c == fence_char).count();
                    if run >= fence_len && rest[run..].iter().all(|&c| is_space_or_tab(c)) {
                        self.finalize(block);
                        return Continuation::LineDone;
                    }
                }
                let skip = self.indent.min(fence_offset);
                self.advance(skip, true);
                Continuation::Matched
            }
            NodeKind::CodeBlock { fenced: false, .. } => {
                if self.indent >= 4 {
                    self.advance(4, true);
                    Continuation::Matched
                } else if self.blank {
                    self.advance_to_next_nonspace();
                    Continuation::Matched
                } else {
                    Continuation::NotMatched
                }
            }
            NodeKind::HtmlBlock { .. } => {
                if self.blank && self.data(block).html_kind >= 6 {
                    Continuation::NotMatched
                } else {
                    Continuation::Matched
                }
            }
            NodeKind::Paragraph | NodeKind::Table { .. } => {
                if self.blank {
                    Continuation::NotMatched
                } else {
                    Continuation::Matched
                }
            }
            NodeKind::List { .. } | NodeKind::Document => Continuation::Matched,
            _ => Continuation::NotMatched,
        }
    }

    /// Looks for the start of a block at the next non-space character. Returns the new block
    /// and whether it is a leaf (nothing else can start in it on this line).
    fn try_start(&mut self, container: NodeId) -> Option<(NodeId, bool)> {
        let nn = self.next_nonspace;
        let line = self.line;
        let rest = &line[nn..];
        let first = rest.as_bytes().first().copied();
        let lazy_paragraph = self.is_paragraph(self.tip);

        if self.indent >= 4 {
            // An indented code block cannot interrupt a paragraph or a table (the line is a
            // row of the table).
            if self.blank
                || lazy_paragraph
                || matches!(self.kind(container), NodeKind::Table { .. })
            {
                return None;
            }
            self.advance(4, true);
            let column = self.char_column(self.offset);
            let block = self.add_child(
                container,
                NodeKind::CodeBlock {
                    fenced: false,
                    info: String::new(),
                    literal: String::new(),
                },
                column,
            );
            return Some((block, true));
        }
        let column = self.char_column(nn);
        let depth = self.data(container).depth;

        // Block quote.
        if first == Some(b'>') {
            if depth >= self.max_nesting {
                return None;
            }
            self.advance_to_next_nonspace();
            self.advance(1, false);
            if self.byte(self.offset).is_some_and(is_space_or_tab) {
                self.advance(1, true);
            }
            let block = self.add_child(container, NodeKind::BlockQuote, column);
            return Some((block, false));
        }

        // ATX heading.
        if first == Some(b'#') {
            let level = rest.bytes().take_while(|&c| c == b'#').count();
            if level <= 6
                && rest
                    .as_bytes()
                    .get(level)
                    .is_none_or(|&c| is_space_or_tab(c))
            {
                let mut content = rest[level..].trim_matches(|c| c == ' ' || c == '\t');
                let without_closing = content.trim_end_matches('#');
                if without_closing.is_empty() {
                    content = "";
                } else if without_closing.ends_with([' ', '\t']) {
                    content = without_closing.trim_end_matches([' ', '\t']);
                }
                let block = self.add_child(
                    container,
                    NodeKind::Heading {
                        level: level as u8,
                        setext: false,
                    },
                    column,
                );
                self.data_mut(block).content = content.to_string();
                self.line_done = true;
                return Some((block, true));
            }
        }

        // Fenced code block.
        if let Some(c @ (b'`' | b'~')) = first {
            let len = rest.bytes().take_while(|&b| b == c).count();
            let info = &rest[len..];
            if len >= 3 && !(c == b'`' && info.contains('`')) {
                let info = unescape(info.trim_matches(|ch| ch == ' ' || ch == '\t'));
                let fence_offset = self.indent;
                let block = self.add_child(
                    container,
                    NodeKind::CodeBlock {
                        fenced: true,
                        info,
                        literal: String::new(),
                    },
                    column,
                );
                let data = self.data_mut(block);
                data.fence_char = c;
                data.fence_len = len;
                data.fence_offset = fence_offset;
                self.line_done = true;
                return Some((block, true));
            }
        }

        // HTML block.
        if first == Some(b'<')
            && let Some(kind) = html_block_start(rest, !lazy_paragraph)
        {
            let block = self.add_child(
                container,
                NodeKind::HtmlBlock {
                    literal: String::new(),
                },
                column,
            );
            self.data_mut(block).html_kind = kind;
            return Some((block, true));
        }

        // GFM table: a delimiter row under the last line of a paragraph, with as many cells.
        if self.gfm
            && self.is_paragraph(container)
            && let Some((alignments, delimiter_pipe)) = delimiter_row(rest)
            && let Some(table) = self.start_table(container, alignments, delimiter_pipe)
        {
            self.line_done = true;
            return Some((table, true));
        }

        // Setext heading underline.
        if let Some(c @ (b'=' | b'-')) = first
            && self.is_paragraph(container)
        {
            let run = rest.bytes().take_while(|&b| b == c).count();
            if rest[run..].bytes().all(is_space_or_tab) {
                let content = std::mem::take(&mut self.data_mut(container).content);
                let used = parse_reference_defs(&content, &mut self.refs);
                let remaining = content[used..].trim_end().to_string();
                if !remaining.is_empty() {
                    self.close_unmatched();
                    *self.doc.kind_mut(container) = NodeKind::Heading {
                        level: if c == b'=' { 1 } else { 2 },
                        setext: true,
                    };
                    self.data_mut(container).content = remaining;
                    self.line_done = true;
                    return Some((container, true));
                }
                self.data_mut(container).content = remaining;
            }
        }

        // Thematic break.
        if let Some(c @ (b'*' | b'-' | b'_')) = first {
            let mut count = 0;
            let mut ok = true;
            for b in rest.bytes() {
                if b == c {
                    count += 1;
                } else if !is_space_or_tab(b) {
                    ok = false;
                    break;
                }
            }
            if ok && count >= 3 {
                let block = self.add_child(container, NodeKind::ThematicBreak, column);
                self.line_done = true;
                return Some((block, true));
            }
        }

        // List item.
        self.try_list_item(container, column, depth)
    }

    fn try_list_item(
        &mut self,
        container: NodeId,
        column: u32,
        depth: usize,
    ) -> Option<(NodeId, bool)> {
        if depth >= self.max_nesting {
            return None;
        }
        let nn = self.next_nonspace;
        let b = self.line.as_bytes();
        let (kind, marker_len) = match b.get(nn)? {
            &c @ (b'-' | b'+' | b'*') => (ListKind::Bullet(c), 1),
            c if c.is_ascii_digit() => {
                let digits = b[nn..].iter().take_while(|c| c.is_ascii_digit()).count();
                if digits > 9 {
                    return None;
                }
                let delimiter = *b.get(nn + digits)?;
                if delimiter != b'.' && delimiter != b')' {
                    return None;
                }
                let start: u32 = self.line[nn..nn + digits]
                    .parse()
                    .expect("at most 9 digits");
                (ListKind::Ordered { start, delimiter }, digits + 1)
            }
            _ => return None,
        };
        let after = nn + marker_len;
        if !b.get(after).is_none_or(|&c| is_space_or_tab(c)) {
            return None;
        }
        let blank_after = b[after..].iter().all(|&c| is_space_or_tab(c));
        if self.is_paragraph(container) {
            // A list can interrupt a paragraph only if it starts with 1 and the item is not empty.
            if blank_after || matches!(kind, ListKind::Ordered { start, .. } if start != 1) {
                return None;
            }
        }
        let marker_offset = self.indent;
        self.advance_to_next_nonspace();
        self.advance(marker_len, false);
        let marker_end_column = self.column;
        let (saved_offset, saved_partial) = (self.offset, self.partial_tab);
        self.find_next_nonspace();
        let spaces = self.next_nonspace_column - marker_end_column;
        let padding = if blank_after || spaces >= 5 {
            // The content starts one space after the marker (an indented code block, or a blank line).
            self.offset = saved_offset;
            self.column = marker_end_column;
            self.partial_tab = saved_partial;
            if self.byte(self.offset).is_some_and(is_space_or_tab) {
                self.advance(1, true);
            }
            marker_len + 1
        } else {
            self.advance_to_next_nonspace();
            marker_len + spaces
        };

        let same_list = match self.kind(container) {
            NodeKind::List {
                kind: list_kind, ..
            } => match (list_kind, &kind) {
                (ListKind::Bullet(a), ListKind::Bullet(b)) => a == b,
                (
                    ListKind::Ordered { delimiter: a, .. },
                    ListKind::Ordered { delimiter: b, .. },
                ) => a == b,
                _ => false,
            },
            _ => false,
        };
        let list = if same_list {
            container
        } else {
            self.add_child(container, NodeKind::List { kind, tight: true }, column)
        };
        let item = self.add_child(list, NodeKind::Item, column);
        let data = self.data_mut(item);
        data.marker_offset = marker_offset;
        data.padding = padding;
        Some((item, false))
    }

    /// Adds a new open block as the last child of `parent`, closing `parent` and its
    /// ancestors while they cannot contain it.
    fn add_child(&mut self, mut parent: NodeId, kind: NodeKind, column: u32) -> NodeId {
        self.close_unmatched();
        while !can_contain(self.kind(parent), &kind) {
            let grandparent = self.parent(parent);
            self.finalize(parent);
            parent = grandparent;
        }
        let counts = matches!(kind, NodeKind::BlockQuote | NodeKind::Item);
        let depth = self.data(parent).depth + usize::from(counts);
        let id = self.doc.new_node(kind, self.line_no, column);
        self.doc.append_child(parent, id);
        debug_assert_eq!(id.index(), self.data.len());
        self.data.push(BlockData {
            open: true,
            start_line: self.line_no,
            end_line: self.line_no,
            depth,
            ..BlockData::default()
        });
        self.tip = id;
        id
    }

    /// Turns the last line of `paragraph` into the header row of a table whose delimiter row
    /// is the current line, if the header has as many cells as the delimiter row. The lines
    /// before the header stay a paragraph. Returns the table.
    fn start_table(
        &mut self,
        paragraph: NodeId,
        alignments: Vec<Alignment>,
        delimiter_pipe: bool,
    ) -> Option<NodeId> {
        let content = &self.data(paragraph).content;
        let body = content.strip_suffix('\n').unwrap_or(content);
        let header_start = body.rfind('\n').map_or(0, |k| k + 1);
        let header = &body[header_start..];
        // Only the last line is read here, so that a long paragraph of rows that do not
        // match is not read again on each line.
        if !(delimiter_pipe || has_unescaped_pipe(header))
            || split_row(header).len() != alignments.len()
        {
            return None;
        }
        // The header must not be part of the link reference definitions before it. The
        // definitions read here stay in `refs` even when no table starts: the paragraph reads
        // the same ones again when it closes, and the first definition of a label wins, so the
        // result is the same.
        let content = std::mem::take(&mut self.data_mut(paragraph).content);
        let used = parse_reference_defs(&content, &mut self.refs);
        if used > header_start {
            self.data_mut(paragraph).content = content;
            return None;
        }
        self.close_unmatched();
        let header = content[header_start..].trim_end_matches('\n').to_string();
        let column = self.doc.node(paragraph).column;
        let header_line = self.line_no - 1;
        let table = if header_start == 0 {
            *self.doc.kind_mut(paragraph) = NodeKind::Table { alignments };
            paragraph
        } else {
            self.data_mut(paragraph).content = content[..header_start].to_string();
            let parent = self.parent(paragraph);
            self.finalize(paragraph);
            let table = self.add_child(parent, NodeKind::Table { alignments }, column);
            self.doc.node_mut(table).line = header_line;
            self.data_mut(table).start_line = header_line;
            table
        };
        self.add_table_row(table, &header, true);
        Some(table)
    }

    /// Adds a row to `table` from the text of a line: as many cells as the table has
    /// columns, the extra ones dropped and the missing ones empty (within the budget).
    fn add_table_row(&mut self, table: NodeId, text: &str, header: bool) {
        let NodeKind::Table { alignments } = self.kind(table) else {
            unreachable!("rows are added to tables")
        };
        let alignments = alignments.clone();
        let mut cells = split_row(text);
        cells.truncate(alignments.len());
        let missing = alignments.len() - cells.len();
        let width = if missing <= self.padding_budget {
            self.padding_budget -= missing;
            alignments.len()
        } else {
            self.padding_budget = 0;
            cells.len()
        };
        let (line, column) = {
            let node = self.doc.node(table);
            (if header { node.line } else { self.line_no }, node.column)
        };
        let row = self.add_leaf(table, NodeKind::TableRow { header }, line, column);
        let mut cells = cells.into_iter();
        for &alignment in &alignments[..width] {
            let cell = self.add_leaf(row, NodeKind::TableCell { header, alignment }, line, column);
            match cells.next() {
                Some(text) if !text.is_empty() => self.inline_text.push((cell, text)),
                _ => {}
            }
        }
    }

    /// Adds a closed node under `parent` that takes no lines itself (table rows and cells,
    /// task list checkboxes), keeping the block data in step with the nodes.
    fn add_leaf(&mut self, parent: NodeId, kind: NodeKind, line: u32, column: u32) -> NodeId {
        let id = self.doc.new_node(kind, line, column);
        self.doc.append_child(parent, id);
        debug_assert_eq!(id.index(), self.data.len());
        self.data.push(BlockData {
            open: false,
            start_line: line,
            end_line: line,
            ..BlockData::default()
        });
        id
    }

    /// Whether `paragraph` is the first block of a list item (where a task list item marker
    /// may start it).
    fn starts_item(&self, paragraph: NodeId) -> bool {
        let node = self.doc.node(paragraph);
        node.prev_sibling().is_none()
            && node
                .parent()
                .is_some_and(|parent| matches!(self.kind(parent), NodeKind::Item))
    }

    /// Closes the blocks that the current line did not continue (once per line).
    fn close_unmatched(&mut self) {
        if self.all_closed {
            return;
        }
        while self.old_tip != self.last_matched {
            let parent = self.parent(self.old_tip);
            let block = self.old_tip;
            self.finalize(block);
            self.old_tip = parent;
        }
        self.all_closed = true;
    }

    /// Adds the rest of the line (from `offset`) to the content of `block`.
    fn add_line(&mut self, block: NodeId) {
        if self.partial_tab {
            self.offset += 1;
            let to_tab = 4 - self.column % 4;
            let content = &mut self.data[block.index()].content;
            content.extend(std::iter::repeat_n(' ', to_tab));
        }
        let rest = &self.line[self.offset.min(self.line.len())..];
        let content = &mut self.data[block.index()].content;
        content.push_str(rest);
        content.push('\n');
    }

    /// Closes `block`: the definitions of a paragraph, the text of code and HTML blocks,
    /// and whether a list is tight.
    fn finalize(&mut self, block: NodeId) {
        self.data_mut(block).open = false;
        if let Some(parent) = self.doc.node(block).parent() {
            self.tip = parent;
        }
        match self.kind(block) {
            NodeKind::Paragraph => {
                let content = std::mem::take(&mut self.data_mut(block).content);
                let used = parse_reference_defs(&content, &mut self.refs);
                let text = content[used..].trim_end_matches([' ', '\t', '\n']);
                if text.is_empty() {
                    // Removed from the tree at the end: until then it still separates the
                    // blocks of a list item for tightness.
                    self.data_mut(block).only_definitions = true;
                } else if self.gfm
                    && self.starts_item(block)
                    && let Some(checked) = task_marker(text)
                {
                    let (line, column) = {
                        let node = self.doc.node(block);
                        (node.line, node.column)
                    };
                    self.add_leaf(block, NodeKind::TaskCheckbox { checked }, line, column);
                    // The whitespace after the marker stays in the text.
                    self.inline_text.push((block, text[3..].to_string()));
                } else {
                    self.inline_text.push((block, text.to_string()));
                }
            }
            NodeKind::Heading { .. } => {
                let content = std::mem::take(&mut self.data_mut(block).content);
                let text = content.trim_end_matches([' ', '\t', '\n']).to_string();
                self.inline_text.push((block, text));
            }
            NodeKind::CodeBlock { fenced, .. } => {
                let fenced = *fenced;
                let mut content = std::mem::take(&mut self.data_mut(block).content);
                if !fenced {
                    // Trailing blank lines are not part of an indented code block.
                    let mut keep = content.len();
                    for line in content.split_inclusive('\n').rev() {
                        if line.bytes().all(|c| c == b' ' || c == b'\t' || c == b'\n') {
                            keep -= line.len();
                        } else {
                            break;
                        }
                    }
                    content.truncate(keep);
                }
                if let NodeKind::CodeBlock { literal, .. } = self.doc.kind_mut(block) {
                    *literal = content;
                }
            }
            NodeKind::HtmlBlock { .. } => {
                let content = std::mem::take(&mut self.data_mut(block).content);
                if let NodeKind::HtmlBlock { literal } = self.doc.kind_mut(block) {
                    *literal = content;
                }
            }
            NodeKind::List { .. } => {
                let tight = self.list_is_tight(block);
                if let NodeKind::List { tight: t, .. } = self.doc.kind_mut(block) {
                    *t = tight;
                }
            }
            _ => {}
        }
    }

    /// A list is loose if a blank line separates two of its items, or two blocks directly
    /// inside one of its items.
    fn list_is_tight(&self, list: NodeId) -> bool {
        let mut item = self.doc.node(list).first_child();
        while let Some(id) = item {
            let next = self.doc.node(id).next_sibling();
            if let Some(next) = next
                && self.data(next).start_line > self.data(id).end_line + 1
            {
                return false;
            }
            let mut child = self.doc.node(id).first_child();
            while let Some(c) = child {
                let following = self.doc.node(c).next_sibling();
                if let Some(f) = following
                    && self.data(f).start_line > self.data(c).end_line + 1
                {
                    return false;
                }
                child = following;
            }
            item = next;
        }
        true
    }
}
