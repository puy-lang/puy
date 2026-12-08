//! The second phase: the inlines of each paragraph and heading (CommonMark's appendix,
//! "Phase 2"), with a delimiter stack for emphasis and a bracket stack for links.
//!
//! Every search that could be repeated from many starting points remembers its answer, so
//! that the time stays proportional to the length of the input (docs/design/apps.md 3.6):
//! the closing backtick runs, the ends of raw HTML constructs and the extent of link
//! destinations.
//!
//! The memory stays proportional too, with a small constant: the inlines of a block are
//! first parsed into a tree of small items whose text is a range of the block's text (no
//! allocation per item), and only then copied into the document, with adjacent text joined.
//! An input made of brackets or delimiters that match nothing becomes one text node.

use std::collections::HashMap;

use crate::Options;
use crate::block::{Blocks, LinkRef};
use crate::gfm::find_autolinks;
use crate::scan::{
    HtmlCaches, entity_at, is_ascii_punct, is_unicode_punct, is_unicode_whitespace,
    is_valid_label_text, normalize_label, scan_autolink, scan_html_tag, scan_link_label,
    scan_pointy_destination, scan_title, skip_ws_one_newline, unescape,
};
use crate::tree::{Document, Linked, Links, NodeId, NodeKind, Tree};

/// The longest text of a block whose inlines are parsed: positions in it fit in `u32` (with
/// one past the end). A longer text is written as it is, as one text node.
const MAX_INLINE_TEXT: usize = u32::MAX as usize - 1;

/// The smallest budget for the URLs and titles that reference links copy (3.6).
const MIN_REFERENCE_BUDGET: usize = 64 * 1024;

/// The source of each link and image around its text (`[` or `![`, and `](url)`,
/// `][label]` or `]`; `<` and `>` for an autolink), to write it back as text when it nests
/// too deeply.
type LinkMarkers = HashMap<NodeId, (&'static str, String)>;

pub(crate) fn parse_inlines(blocks: Blocks, input_len: usize, options: &Options) -> Document {
    let Blocks {
        mut doc,
        refs,
        inline_text,
    } = blocks;
    let mut budget = (input_len.saturating_mul(10)).max(MIN_REFERENCE_BUDGET);
    let max_nesting = options.nesting_limit();
    // In document order, so that the budget of reference links goes to the first ones.
    let mut inline_text = inline_text;
    inline_text.sort_by_key(|(block, _)| *block);
    for (block, text) in &inline_text {
        if text.len() > MAX_INLINE_TEXT {
            let (line, column) = (doc.node(*block).line, doc.node(*block).column);
            let node = doc.new_node(NodeKind::Text(text.clone()), line, column);
            doc.append_child(*block, node);
            continue;
        }
        let mut parser = InlineParser::new(&refs, text, &mut budget);
        parser.gfm = options.gfm;
        parser.parse();
        let mut markers = parser.copy_into(&mut doc, *block, max_nesting);
        if options.gfm {
            // The links it makes may nest too deeply; the rest were limited when copied.
            extended_autolinks(&mut doc, *block, &mut markers);
            limit_nesting(&mut doc, *block, max_nesting, &markers);
        }
        merge_text(&mut doc, *block);
    }
    doc
}

/// The index of an [`Item`] in the parser's tree.
type ItemId = u32;

/// The item that stands for the block.
const ROOT: ItemId = 0;

/// What an [`Item`] is.
#[derive(Clone, Copy)]
enum ItemKind {
    /// The block.
    Root,
    /// `text[start..end]`, where `text` is the block's text, or the parser's `owned` text
    /// (character references) when `owned`. Text that follows plain text in the block's
    /// text is added to it; a bracket or a delimiter (not `plain`) stays an item of its own.
    Text {
        start: u32,
        end: u32,
        owned: bool,
        plain: bool,
    },
    SoftBreak,
    HardBreak,
    Emph(u8),
    Strong(u8),
    Strikethrough(u8),
    /// `others[i]`: a code span, raw HTML, a link or an image.
    Other(u32),
}

/// An inline of the block being parsed: 32 bytes, with no allocation of its own.
struct Item {
    kind: ItemKind,
    links: Links,
}

const _: () = assert!(size_of::<Item>() == 32);

impl Linked for Item {
    fn links(&self) -> &Links {
        &self.links
    }

    fn links_mut(&mut self) -> &mut Links {
        &mut self.links
    }
}

/// An inline that needs more than an [`Item`] holds.
struct Other {
    kind: NodeKind,
    /// A link's or image's markers: the text before it and the range of the block's text
    /// after it.
    markers: Option<(&'static str, u32, u32)>,
}

/// A position in the text of a block.
fn pos32(pos: usize) -> u32 {
    u32::try_from(pos).expect("the text is at most `MAX_INLINE_TEXT` bytes")
}

/// The index that stands for no delimiter in [`Delim`]'s links.
const NO_DELIM: u32 = u32::MAX;

/// A delimiter run on the stack: 24 bytes.
struct Delim {
    /// The run's item, whose text is empty until the delimiter is taken off the stack and
    /// starts where the run starts.
    node: ItemId,
    count: u32,
    orig_count: u32,
    /// The delimiters below and above on the stack ([`NO_DELIM`] for none).
    prev: u32,
    next: u32,
    ch: u8,
    can_open: bool,
    can_close: bool,
}

const _: () = assert!(size_of::<Delim>() == 24);

impl Delim {
    fn prev(&self) -> Option<u32> {
        (self.prev != NO_DELIM).then_some(self.prev)
    }

    fn next(&self) -> Option<u32> {
        (self.next != NO_DELIM).then_some(self.next)
    }
}

struct Bracket {
    /// The text item `[` or `![`.
    node: ItemId,
    /// The index in the text after the bracket.
    text_start: u32,
    /// The number of delimiters pushed before the bracket.
    delim_bottom: u32,
    image: bool,
}

/// The extent of every link destination without pointy brackets, computed once per text:
/// a destination from `p` ends at the first space or control character, or at the first
/// unescaped `)` that closes more parentheses than were opened after `p`.
struct DestinationIndex {
    /// `depth[i]`: unescaped `(` minus unescaped `)` before `i`.
    depth: Vec<i32>,
    /// `next_lower[p]`: the smallest `j > p` with `depth[j] < depth[p]` (`len + 1` if none).
    next_lower: Vec<u32>,
    /// `next_stop[i]`: the first `j >= i` holding a space or control character (`len` if none).
    next_stop: Vec<u32>,
}

impl DestinationIndex {
    fn new(s: &[u8]) -> Self {
        let n = s.len();
        let mut depth = Vec::with_capacity(n + 1);
        depth.push(0i32);
        let mut escaped = false;
        for &c in s {
            let mut d = *depth.last().expect("starts with one element");
            if !escaped {
                if c == b'(' {
                    d += 1;
                } else if c == b')' {
                    d -= 1;
                }
            }
            escaped = !escaped && c == b'\\';
            depth.push(d);
        }
        let none = u32::try_from(n + 1).expect("the text is at most `MAX_INLINE_TEXT` bytes");
        let mut next_lower = vec![none; n + 1];
        let mut stack: Vec<usize> = Vec::new();
        for j in (0..=n).rev() {
            while let Some(&top) = stack.last() {
                if depth[top] >= depth[j] {
                    stack.pop();
                } else {
                    break;
                }
            }
            if let Some(&top) = stack.last() {
                next_lower[j] = top as u32;
            }
            stack.push(j);
        }
        let mut next_stop = vec![n as u32; n + 1];
        for i in (0..n).rev() {
            next_stop[i] = if s[i] <= b' ' || s[i] == 0x7f {
                i as u32
            } else {
                next_stop[i + 1]
            };
        }
        DestinationIndex {
            depth,
            next_lower,
            next_stop,
        }
    }

    /// The end of the destination that starts at `p`, if it is a valid one.
    fn end(&self, p: usize) -> Option<usize> {
        let stop = self.next_stop[p] as usize;
        let close = (self.next_lower[p] as usize).saturating_sub(1);
        let end = stop.min(close);
        (end > p && self.depth[end] == self.depth[p]).then_some(end)
    }
}

/// The closing backtick runs, by length, with a cursor per length that only moves forward.
struct BacktickRuns {
    runs: HashMap<usize, (Vec<usize>, usize)>,
}

impl BacktickRuns {
    fn new(s: &[u8]) -> Self {
        let mut runs: HashMap<usize, (Vec<usize>, usize)> = HashMap::new();
        let mut i = 0;
        while i < s.len() {
            if s[i] == b'`' {
                let start = i;
                while i < s.len() && s[i] == b'`' {
                    i += 1;
                }
                runs.entry(i - start).or_default().0.push(start);
            } else {
                i += 1;
            }
        }
        BacktickRuns { runs }
    }

    fn find(&mut self, len: usize, from: usize) -> Option<usize> {
        let (starts, cursor) = self.runs.get_mut(&len)?;
        while *cursor < starts.len() && starts[*cursor] < from {
            *cursor += 1;
        }
        starts.get(*cursor).copied()
    }
}

struct InlineParser<'a> {
    refs: &'a HashMap<String, LinkRef>,
    s: &'a str,
    pos: usize,
    items: Tree<Item>,
    others: Vec<Other>,
    /// The text of character references.
    owned: String,
    delims: Vec<Delim>,
    last_delim: Option<u32>,
    brackets: Vec<Bracket>,
    /// Link openers (`[`, not `![`) below this index in `brackets` are inactive.
    link_barrier: usize,
    backticks: Option<BacktickRuns>,
    destinations: Option<DestinationIndex>,
    html: HtmlCaches,
    budget: &'a mut usize,
    /// Read `~` as strikethrough (GFM).
    gfm: bool,
}

impl<'a> InlineParser<'a> {
    fn new(refs: &'a HashMap<String, LinkRef>, s: &'a str, budget: &'a mut usize) -> Self {
        let mut items = Tree::new();
        let root = items.push(Item {
            kind: ItemKind::Root,
            links: Links::UNLINKED,
        });
        debug_assert_eq!(root, ROOT);
        InlineParser {
            refs,
            s,
            pos: 0,
            items,
            others: Vec::new(),
            owned: String::new(),
            delims: Vec::new(),
            last_delim: None,
            brackets: Vec::new(),
            link_barrier: 0,
            backticks: None,
            destinations: None,
            html: HtmlCaches::default(),
            budget,
            gfm: false,
        }
    }

    /// Adds an item that is not linked into the tree yet.
    fn new_item(&mut self, kind: ItemKind) -> ItemId {
        self.items.push(Item {
            kind,
            links: Links::UNLINKED,
        })
    }

    fn append(&mut self, kind: ItemKind) -> ItemId {
        let id = self.new_item(kind);
        self.items.append_child(ROOT, id);
        id
    }

    fn append_other(
        &mut self,
        kind: NodeKind,
        markers: Option<(&'static str, u32, u32)>,
    ) -> ItemId {
        let index = pos32(self.others.len());
        self.others.push(Other { kind, markers });
        self.append(ItemKind::Other(index))
    }

    /// Appends `s[start..end]` as text, to the last item if it is plain text that ends at
    /// `start`.
    fn text(&mut self, start: usize, end: usize) {
        let (start, end) = (pos32(start), pos32(end));
        if let Some(last) = self.items.links(ROOT).last_child()
            && let ItemKind::Text {
                end: last_end,
                owned: false,
                plain: true,
                ..
            } = self.kind_mut(last)
            && *last_end == start
        {
            *last_end = end;
            return;
        }
        self.append(ItemKind::Text {
            start,
            end,
            owned: false,
            plain: true,
        });
    }

    /// Appends `s[start..end]` as the text of a bracket or a delimiter run.
    fn placeholder(&mut self, start: usize, end: usize) -> ItemId {
        self.append(ItemKind::Text {
            start: pos32(start),
            end: pos32(end),
            owned: false,
            plain: false,
        })
    }

    fn kind_mut(&mut self, id: ItemId) -> &mut ItemKind {
        &mut self.items.nodes[id as usize].kind
    }

    fn parse(&mut self) {
        let b = self.s.as_bytes();
        while self.pos < b.len() {
            match b[self.pos] {
                b'\n' => self.line_ending(false),
                b'\\' => self.backslash(),
                b'`' => self.code_span(),
                c @ (b'*' | b'_') => self.delimiter_run(c),
                b'~' if self.gfm => self.delimiter_run(b'~'),
                b'[' => {
                    let node = self.placeholder(self.pos, self.pos + 1);
                    self.pos += 1;
                    self.push_bracket(node, false);
                }
                b'!' if b.get(self.pos + 1) == Some(&b'[') => {
                    let node = self.placeholder(self.pos, self.pos + 2);
                    self.pos += 2;
                    self.push_bracket(node, true);
                }
                b']' => self.close_bracket(),
                b'<' => self.angle(),
                b'&' => self.entity(),
                _ => {
                    let start = self.pos;
                    self.pos += 1;
                    while self.pos < b.len()
                        && !matches!(
                            b[self.pos],
                            b'\n'
                                | b'\\'
                                | b'`'
                                | b'*'
                                | b'_'
                                | b'~'
                                | b'['
                                | b'!'
                                | b']'
                                | b'<'
                                | b'&'
                        )
                    {
                        self.pos += 1;
                    }
                    self.text(start, self.pos);
                }
            }
        }
        self.process_emphasis(0);
    }

    /// A line ending: a hard break after two or more spaces (or a backslash), a soft break
    /// otherwise. The spaces around it are dropped.
    fn line_ending(&mut self, backslash: bool) {
        let mut hard = backslash;
        if !backslash
            && let Some(last) = self.items.links(ROOT).last_child()
            && let ItemKind::Text {
                start,
                end,
                owned,
                plain,
            } = self.items.nodes[last as usize].kind
        {
            let base = if owned { self.owned.as_str() } else { self.s };
            let text = &base[start as usize..end as usize];
            let spaces = text.len() - text.trim_end_matches(' ').len();
            hard = spaces >= 2;
            let trimmed = text.trim_end_matches([' ', '\t']).len();
            *self.kind_mut(last) = ItemKind::Text {
                start,
                end: start + pos32(trimmed),
                owned,
                plain,
            };
        }
        self.append(if hard {
            ItemKind::HardBreak
        } else {
            ItemKind::SoftBreak
        });
        self.pos += if backslash { 2 } else { 1 };
        let b = self.s.as_bytes();
        while self.pos < b.len() && (b[self.pos] == b' ' || b[self.pos] == b'\t') {
            self.pos += 1;
        }
    }

    fn backslash(&mut self) {
        let b = self.s.as_bytes();
        match b.get(self.pos + 1) {
            Some(b'\n') => self.line_ending(true),
            Some(&c) if is_ascii_punct(c) => {
                self.text(self.pos + 1, self.pos + 2);
                self.pos += 2;
            }
            _ => {
                self.text(self.pos, self.pos + 1);
                self.pos += 1;
            }
        }
    }

    fn code_span(&mut self) {
        let b = self.s.as_bytes();
        let start = self.pos;
        let mut end = start;
        while end < b.len() && b[end] == b'`' {
            end += 1;
        }
        let len = end - start;
        let runs = self.backticks.get_or_insert_with(|| BacktickRuns::new(b));
        match runs.find(len, end) {
            Some(close) => {
                let raw = &self.s[end..close];
                let mut content = raw.replace('\n', " ");
                if content.len() >= 2
                    && content.starts_with(' ')
                    && content.ends_with(' ')
                    && content.bytes().any(|c| c != b' ')
                {
                    content = content[1..content.len() - 1].to_string();
                }
                self.append_other(NodeKind::Code(content), None);
                self.pos = close + len;
            }
            None => {
                self.text(start, end);
                self.pos = end;
            }
        }
    }

    fn delimiter_run(&mut self, c: u8) {
        let b = self.s.as_bytes();
        let start = self.pos;
        let mut end = start;
        while end < b.len() && b[end] == c {
            end += 1;
        }
        let before = self.s[..start].chars().next_back().unwrap_or('\n');
        let after = self.s[end..].chars().next().unwrap_or('\n');
        let (ws_before, ws_after) = (is_unicode_whitespace(before), is_unicode_whitespace(after));
        let (punct_before, punct_after) = (is_unicode_punct(before), is_unicode_punct(after));
        let left = !ws_after && (!punct_after || ws_before || punct_before);
        let right = !ws_before && (!punct_before || ws_after || punct_after);
        let (can_open, can_close) = if c != b'_' {
            (left, right)
        } else {
            (
                left && (!right || punct_before),
                right && (!left || punct_after),
            )
        };
        let count = end - start;
        self.pos = end;
        // GFM strikethrough takes one or two tildes; longer runs are text.
        if (!can_open && !can_close) || (c == b'~' && count > 2) {
            self.text(start, end);
            return;
        }
        // Empty until the delimiter is taken off the stack (`remove_delim`).
        let node = self.placeholder(start, start);
        let idx = pos32(self.delims.len());
        self.delims.push(Delim {
            node,
            count: pos32(count),
            orig_count: pos32(count),
            prev: self.last_delim.unwrap_or(NO_DELIM),
            next: NO_DELIM,
            ch: c,
            can_open,
            can_close,
        });
        if let Some(last) = self.last_delim {
            self.delims[last as usize].next = idx;
        }
        self.last_delim = Some(idx);
    }

    /// Takes a delimiter off the stack and writes what is left of its run as text.
    fn remove_delim(&mut self, idx: u32) {
        let (prev, next, node, count) = {
            let d = &self.delims[idx as usize];
            (d.prev(), d.next(), d.node, d.count)
        };
        if let Some(p) = prev {
            self.delims[p as usize].next = next.unwrap_or(NO_DELIM);
        }
        match next {
            Some(n) => self.delims[n as usize].prev = prev.unwrap_or(NO_DELIM),
            None => self.last_delim = prev,
        }
        if count == 0 {
            self.items.detach(node);
        } else if let ItemKind::Text { start, .. } = *self.kind_mut(node) {
            // Every character of the run is the same: any `count` of them will do.
            *self.kind_mut(node) = ItemKind::Text {
                start,
                end: start + count,
                owned: false,
                plain: false,
            };
        }
    }

    /// The first delimiter on the stack with an index of at least `bottom`.
    fn first_delim_from(&self, bottom: u32) -> Option<u32> {
        let mut cur = self.last_delim?;
        if cur < bottom {
            return None;
        }
        while let Some(prev) = self.delims[cur as usize].prev() {
            if prev < bottom {
                break;
            }
            cur = prev;
        }
        Some(cur)
    }

    /// Matches the emphasis delimiters above `bottom` (CommonMark's "process emphasis").
    fn process_emphasis(&mut self, bottom: u32) {
        // The lowest index an opener may have, by closer character, length mod 3 (the
        // length, for tildes) and whether the closer can also open.
        let mut openers_bottom = [[[bottom; 2]; 3]; 3];
        let mut current = self.first_delim_from(bottom);
        while let Some(closer) = current {
            let closer_delim = &self.delims[closer as usize];
            if !closer_delim.can_close {
                current = closer_delim.next();
                continue;
            }
            let (ch, orig, closer_can_open) = (
                closer_delim.ch,
                closer_delim.orig_count,
                closer_delim.can_open,
            );
            let by_char = match ch {
                b'*' => 0,
                b'_' => 1,
                _ => 2,
            };
            let slot =
                &mut openers_bottom[by_char][(orig % 3) as usize][usize::from(closer_can_open)];
            let lowest = *slot;
            let mut opener = closer_delim.prev();
            let mut found = None;
            while let Some(o) = opener {
                if o < lowest {
                    break;
                }
                let d = &self.delims[o as usize];
                if d.ch == ch && d.can_open && ch == b'~' {
                    // Strikethrough: an opener of the same length.
                    if d.orig_count == orig {
                        found = Some(o);
                        break;
                    }
                } else if d.ch == ch && d.can_open {
                    let odd = (d.can_close || closer_can_open)
                        && (d.orig_count + orig).is_multiple_of(3)
                        && !(d.orig_count.is_multiple_of(3) && orig.is_multiple_of(3));
                    if !odd {
                        found = Some(o);
                        break;
                    }
                }
                opener = d.prev();
            }
            let Some(opener) = found else {
                *slot = closer;
                let next = self.delims[closer as usize].next();
                if !closer_can_open {
                    self.remove_delim(closer);
                }
                current = next;
                continue;
            };
            let (o, c) = (opener as usize, closer as usize);
            let used = if ch == b'~' {
                orig
            } else if self.delims[o].count >= 2 && self.delims[c].count >= 2 {
                2
            } else {
                1
            };
            self.delims[o].count -= used;
            self.delims[c].count -= used;
            let kind = if ch == b'~' {
                ItemKind::Strikethrough(used as u8)
            } else if used == 2 {
                ItemKind::Strong(ch)
            } else {
                ItemKind::Emph(ch)
            };
            let emph = self.new_item(kind);
            let opener_node = self.delims[o].node;
            let closer_node = self.delims[c].node;
            self.items.insert_after(opener_node, emph);
            self.items.move_siblings(emph, Some(closer_node), emph);
            // The delimiters between them can no longer match.
            let mut between = self.delims[o].next();
            while let Some(d) = between {
                if d == closer {
                    break;
                }
                between = self.delims[d as usize].next();
                self.remove_delim(d);
            }
            if self.delims[o].count == 0 {
                self.remove_delim(opener);
            }
            if self.delims[c].count == 0 {
                let next = self.delims[c].next();
                self.remove_delim(closer);
                current = next;
            }
        }
        while let Some(last) = self.last_delim {
            if last < bottom {
                break;
            }
            self.remove_delim(last);
        }
    }

    fn push_bracket(&mut self, node: ItemId, image: bool) {
        self.brackets.push(Bracket {
            node,
            text_start: pos32(self.pos),
            delim_bottom: pos32(self.delims.len()),
            image,
        });
    }

    fn pop_bracket(&mut self) -> Bracket {
        let bracket = self.brackets.pop().expect("a bracket is open");
        self.link_barrier = self.link_barrier.min(self.brackets.len());
        bracket
    }

    /// `]`: a link or image if an opener and a destination match (CommonMark's "look for
    /// link or image"), the text `]` otherwise.
    fn close_bracket(&mut self) {
        let close = self.pos;
        self.pos += 1;
        let Some(opener) = self.brackets.last() else {
            self.text(close, close + 1);
            return;
        };
        if !opener.image && self.brackets.len() - 1 < self.link_barrier {
            self.pop_bracket();
            self.text(close, close + 1);
            return;
        }
        let text_start = opener.text_start as usize;
        let image = opener.image;
        let b = self.s.as_bytes();
        let mut target = None;
        if b.get(self.pos) == Some(&b'(') {
            target = self.inline_link(self.pos + 1);
        }
        if target.is_none() {
            target = self.reference_link(text_start, close);
        }
        let Some((url, title, end)) = target else {
            self.pop_bracket();
            self.text(close, close + 1);
            return;
        };
        let opener = self.pop_bracket();
        let (kind, open) = if image {
            (NodeKind::Image { url, title }, "![")
        } else {
            (NodeKind::Link { url, title }, "[")
        };
        let index = pos32(self.others.len());
        self.others.push(Other {
            kind,
            markers: Some((open, pos32(close), pos32(end))),
        });
        let link = self.new_item(ItemKind::Other(index));
        self.items.insert_after(opener.node, link);
        self.items.move_siblings(link, None, link);
        self.process_emphasis(opener.delim_bottom);
        self.items.detach(opener.node);
        if !image {
            // No links inside links.
            self.link_barrier = self.brackets.len();
        }
        self.pos = end;
    }

    /// An inline link's `(destination "title")` from `start` (after `(`).
    fn inline_link(&mut self, start: usize) -> Option<(String, String, usize)> {
        let b = self.s.as_bytes();
        let i = skip_ws_one_newline(self.s, start);
        let (raw_dest, dest_end) = match b.get(i) {
            Some(b'<') => {
                let dest = scan_pointy_destination(self.s, i)?;
                (dest.raw, dest.end)
            }
            Some(b')') => ("", i),
            Some(_) => {
                let index = self
                    .destinations
                    .get_or_insert_with(|| DestinationIndex::new(b));
                let end = index.end(i)?;
                (&self.s[i..end], end)
            }
            None => return None,
        };
        let j = skip_ws_one_newline(self.s, dest_end);
        let mut title = "";
        let mut after = dest_end;
        // Each title ends at the next unescaped quote of its kind, and another title can only
        // start at such a quote, so these scans never overlap: no cache is needed.
        if j > dest_end
            && let Some((raw, end)) = scan_title(self.s, j)
        {
            title = raw;
            after = end;
        }
        let k = skip_ws_one_newline(self.s, after);
        if b.get(k) != Some(&b')') {
            return None;
        }
        Some((unescape(raw_dest), unescape(title), k + 1))
    }

    /// A full, collapsed or shortcut reference link after the `]` at `close`.
    fn reference_link(
        &mut self,
        text_start: usize,
        close: usize,
    ) -> Option<(String, String, usize)> {
        let b = self.s.as_bytes();
        let after = close + 1;
        let mut label = None;
        let mut end = after;
        if b.get(after) == Some(&b'[')
            && let Some(label_end) = scan_link_label(self.s, after)
        {
            end = label_end;
            if label_end > after + 2 {
                label = Some(&self.s[after + 1..label_end - 1]);
            }
        }
        let label = match label {
            Some(label) => label,
            None => {
                let text = &self.s[text_start..close];
                if !is_valid_label_text(text) {
                    return None;
                }
                text
            }
        };
        let key = normalize_label(label);
        if key.is_empty() {
            return None;
        }
        let def = self.refs.get(&key)?;
        let cost = def.url.len() + def.title.len();
        if cost > *self.budget {
            return None;
        }
        *self.budget -= cost;
        Some((def.url.clone(), def.title.clone(), end))
    }

    /// `<`: an autolink, raw HTML or the text `<`.
    fn angle(&mut self) {
        let start = self.pos;
        if let Some((url, _, end)) = scan_autolink(self.s, start) {
            let link = self.append_other(
                NodeKind::Link {
                    url,
                    title: String::new(),
                },
                Some(("<", pos32(end - 1), pos32(end))),
            );
            let text = self.new_item(ItemKind::Text {
                start: pos32(start + 1),
                end: pos32(end - 1),
                owned: false,
                plain: false,
            });
            self.items.append_child(link, text);
            self.pos = end;
            return;
        }
        if let Some((_, end)) = scan_html_tag(self.s, start, &mut self.html) {
            let raw = self.s[start..end].to_string();
            self.append_other(NodeKind::HtmlInline(raw), None);
            self.pos = end;
            return;
        }
        self.text(start, start + 1);
        self.pos += 1;
    }

    fn entity(&mut self) {
        match entity_at(self.s, self.pos) {
            Some((text, end)) => {
                let start = pos32(self.owned.len());
                text.push_to(&mut self.owned);
                let end_owned = pos32(self.owned.len());
                self.append(ItemKind::Text {
                    start,
                    end: end_owned,
                    owned: true,
                    plain: false,
                });
                self.pos = end;
            }
            None => {
                self.text(self.pos, self.pos + 1);
                self.pos += 1;
            }
        }
    }

    /// Copies the parsed inlines to the end of `block`'s children, joining adjacent text
    /// and dropping empty text. Emphasis, links and images nested deeper than `max` are
    /// written back as their source text here, before they become nodes, so that a deep
    /// nesting costs no node and no allocation a level. The walk follows the links of the
    /// items and of the nodes, with no stack. Returns the markers of the links and images.
    fn copy_into(mut self, doc: &mut Document, block: NodeId, max: usize) -> LinkMarkers {
        let (line, column) = (doc.node(block).line, doc.node(block).column);
        let mut markers = LinkMarkers::new();
        let mut text = String::new();
        let flush = |doc: &mut Document, parent: NodeId, text: &mut String| {
            if !text.is_empty() {
                let node = doc.new_node(NodeKind::Text(std::mem::take(text)), line, column);
                doc.append_child(parent, node);
            }
        };
        // The item whose children are being copied, the next of them, and the node they go
        // under; the emphasis, links and images around that node; and how many of the
        // items around the current one are written back as text (always the innermost
        // ones, as everything inside one of them is written back too).
        let mut level = ROOT;
        let mut cur = self.items.links(ROOT).first_child();
        let mut parent = block;
        let mut depth = 0usize;
        let mut as_text = 0usize;
        loop {
            let Some(item) = cur else {
                if level == ROOT {
                    flush(doc, parent, &mut text);
                    break;
                }
                if as_text > 0 {
                    let (_, close) = self.markers_of(level).expect("written back as text");
                    self.push_marker(&mut text, close);
                    as_text -= 1;
                } else {
                    flush(doc, parent, &mut text);
                    parent = doc
                        .node(parent)
                        .parent()
                        .expect("an inline is under the block");
                    depth -= 1;
                }
                let links = *self.items.links(level);
                cur = links.next();
                level = links.parent().expect("a child has a parent");
                continue;
            };
            let links = *self.items.links(item);
            if depth >= max
                && let Some((open, _)) = self.markers_of(item)
            {
                self.push_marker(&mut text, open);
                as_text += 1;
                level = item;
                cur = links.first_child();
                continue;
            }
            cur = links.next();
            let mut link_markers = None;
            let kind = match self.items.nodes[item as usize].kind {
                ItemKind::Text {
                    start, end, owned, ..
                } => {
                    let base = if owned { self.owned.as_str() } else { self.s };
                    text.push_str(&base[start as usize..end as usize]);
                    continue;
                }
                ItemKind::Root => unreachable!("the root is not a child"),
                ItemKind::SoftBreak => NodeKind::SoftBreak,
                ItemKind::HardBreak => NodeKind::HardBreak,
                ItemKind::Emph(ch) => NodeKind::Emph(ch),
                ItemKind::Strong(ch) => NodeKind::Strong(ch),
                ItemKind::Strikethrough(n) => NodeKind::Strikethrough(n),
                ItemKind::Other(index) => {
                    let other = &mut self.others[index as usize];
                    link_markers = other.markers;
                    std::mem::replace(&mut other.kind, NodeKind::SoftBreak)
                }
            };
            flush(doc, parent, &mut text);
            let node = doc.new_node(kind, line, column);
            doc.append_child(parent, node);
            if let Some((open, start, end)) = link_markers {
                markers.insert(
                    node,
                    (open, self.s[start as usize..end as usize].to_string()),
                );
            }
            // Only emphasis, links and images have children.
            if let Some(child) = links.first_child() {
                level = item;
                cur = Some(child);
                parent = node;
                depth += 1;
            }
        }
        markers
    }

    /// The source text before and after `item` if it is an emphasis, a link or an image.
    fn markers_of(&self, item: ItemId) -> Option<(Marker, Marker)> {
        match self.items.nodes[item as usize].kind {
            ItemKind::Emph(ch) => Some((Marker::Repeat(ch, 1), Marker::Repeat(ch, 1))),
            ItemKind::Strong(ch) => Some((Marker::Repeat(ch, 2), Marker::Repeat(ch, 2))),
            ItemKind::Strikethrough(n) => Some((Marker::Repeat(b'~', n), Marker::Repeat(b'~', n))),
            ItemKind::Other(index) => self.others[index as usize]
                .markers
                .map(|(open, start, end)| (Marker::Static(open), Marker::Range(start, end))),
            _ => None,
        }
    }

    /// Appends the source text of `marker` to `text`.
    fn push_marker(&self, text: &mut String, marker: Marker) {
        match marker {
            Marker::Repeat(ch, count) => {
                text.extend(std::iter::repeat_n(char::from(ch), usize::from(count)));
            }
            Marker::Static(open) => text.push_str(open),
            Marker::Range(start, end) => text.push_str(&self.s[start as usize..end as usize]),
        }
    }
}

/// The source text of a marker of an emphasis, a link or an image, which
/// [`InlineParser::copy_into`] writes back when they nest too deeply.
#[derive(Clone, Copy)]
enum Marker {
    /// The character, the number of times.
    Repeat(u8, u8),
    Static(&'static str),
    /// A range of the block's text.
    Range(u32, u32),
}

/// Writes the emphasis, links and images nested deeper than `max` inside `block` back as
/// their source text. Only the extended autolinks, found after the inlines are copied, can
/// be that deep here: [`InlineParser::copy_into`] limits the rest.
fn limit_nesting(doc: &mut Document, block: NodeId, max: usize, link_markers: &LinkMarkers) {
    let mut stack = vec![(block, 0usize)];
    while let Some((parent, depth)) = stack.pop() {
        let mut child = doc.node(parent).first_child();
        while let Some(c) = child {
            let next = doc.node(c).next_sibling();
            let markers = match doc.kind(c) {
                NodeKind::Emph(ch) => Some(((*ch as char).to_string(), (*ch as char).to_string())),
                NodeKind::Strong(ch) => {
                    let two: String = [*ch as char, *ch as char].iter().collect();
                    Some((two.clone(), two))
                }
                NodeKind::Strikethrough(count) => {
                    let tildes = "~".repeat(usize::from(*count));
                    Some((tildes.clone(), tildes))
                }
                NodeKind::Link { .. } | NodeKind::Image { .. } => {
                    let (open, close) = link_markers
                        .get(&c)
                        .expect("every link and image has its markers");
                    Some((open.to_string(), close.clone()))
                }
                _ => None,
            };
            let Some((open, close)) = markers else {
                child = next;
                continue;
            };
            if depth < max {
                stack.push((c, depth + 1));
                child = next;
                continue;
            }
            let (line, column) = (doc.node(c).line, doc.node(c).column);
            let open_node = doc.new_node(NodeKind::Text(open), line, column);
            doc.insert_before(c, open_node);
            let close_node = doc.new_node(NodeKind::Text(close), line, column);
            doc.insert_after(c, close_node);
            let first_inner = doc.node(c).first_child();
            doc.unwrap_node(c);
            child = first_inner.or(Some(close_node));
        }
    }
}

/// Turns the GFM extended autolinks in the text under `block` into links, outside links and
/// images. Text must be merged first, so that a text node starts after something else: an
/// extended www or URL autolink may start a text node only at the start of a line or of an
/// emphasis or strikethrough, or after one (after `*`, `_` or `~` in the source).
fn extended_autolinks(doc: &mut Document, block: NodeId, link_markers: &mut LinkMarkers) {
    let mut stack = vec![block];
    while let Some(parent) = stack.pop() {
        let mut child = doc.node(parent).first_child();
        while let Some(c) = child {
            let next = doc.node(c).next_sibling();
            match doc.kind(c) {
                NodeKind::Text(text) => {
                    let start_ok = doc.node(c).prev_sibling().is_none_or(|prev| {
                        matches!(
                            doc.kind(prev),
                            NodeKind::SoftBreak
                                | NodeKind::HardBreak
                                | NodeKind::Emph(_)
                                | NodeKind::Strong(_)
                                | NodeKind::Strikethrough(_)
                                | NodeKind::TaskCheckbox { .. }
                        )
                    });
                    let links = find_autolinks(text, start_ok);
                    if !links.is_empty() {
                        split_autolinks(doc, c, links, link_markers);
                    }
                }
                NodeKind::Link { .. } | NodeKind::Image { .. } => {}
                _ => {
                    if doc.node(c).first_child().is_some() {
                        stack.push(c);
                    }
                }
            }
            child = next;
        }
    }
}

/// Replaces the text node `node` by its text around `links` and the links.
fn split_autolinks(
    doc: &mut Document,
    node: NodeId,
    links: Vec<crate::gfm::Autolink>,
    link_markers: &mut LinkMarkers,
) {
    let NodeKind::Text(text) = std::mem::replace(doc.kind_mut(node), NodeKind::SoftBreak) else {
        unreachable!("called on text nodes")
    };
    let (line, column) = (doc.node(node).line, doc.node(node).column);
    let mut anchor = node;
    let mut plain = 0;
    let mut insert = |doc: &mut Document, kind: NodeKind| {
        let id = doc.new_node(kind, line, column);
        doc.insert_after(anchor, id);
        anchor = id;
        id
    };
    for link in links {
        if link.start > plain {
            insert(doc, NodeKind::Text(text[plain..link.start].to_string()));
        }
        let id = insert(
            doc,
            NodeKind::Link {
                url: link.url,
                title: String::new(),
            },
        );
        let inner = doc.new_node(
            NodeKind::Text(text[link.start..link.end].to_string()),
            line,
            column,
        );
        doc.append_child(id, inner);
        link_markers.insert(id, ("", String::new()));
        plain = link.end;
    }
    if plain < text.len() {
        insert(doc, NodeKind::Text(text[plain..].to_string()));
    }
    doc.detach(node);
}

/// Joins adjacent text nodes and drops empty ones under `block`.
fn merge_text(doc: &mut Document, block: NodeId) {
    let mut stack = vec![block];
    while let Some(parent) = stack.pop() {
        let mut child = doc.node(parent).first_child();
        while let Some(c) = child {
            let next = doc.node(c).next_sibling();
            match doc.kind(c) {
                NodeKind::Text(text) if text.is_empty() => doc.detach(c),
                NodeKind::Text(_) => {
                    if let Some(prev) = doc.node(c).prev_sibling()
                        && matches!(doc.kind(prev), NodeKind::Text(_))
                    {
                        let NodeKind::Text(text) =
                            std::mem::replace(doc.kind_mut(c), NodeKind::SoftBreak)
                        else {
                            unreachable!("matched as text above")
                        };
                        if let NodeKind::Text(prev_text) = doc.kind_mut(prev) {
                            prev_text.push_str(&text);
                        }
                        doc.detach(c);
                    }
                }
                _ => {
                    if doc.node(c).first_child().is_some() {
                        stack.push(c);
                    }
                }
            }
            child = next;
        }
    }
}
