//! The parser: one pass over the source, line by line in the block styles and token by token in
//! the flow styles.
//!
//! The open collections are kept on two explicit stacks (block and flow; no recursion), bounded
//! together by [`MAX_DEPTH`]. A node is read before it is known whether it is a mapping key, so
//! a scalar stays unresolved ([`Raw`]) until it is put in its place: a key is never given a type.
//!
//! Indentation is counted as in the specification: `n` is the indentation of the collection a
//! node is in (-1 for a document), and the lines of the node are indented by more than `n`
//! spaces.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use crate::resolve::{self, Tag};
use crate::{Error, MAX_DEPTH, MAX_NODES, Node, Value, Version};

type Result<T> = std::result::Result<T, Error>;

const TABS: &str = "tabs cannot be used for indentation";
const SEQUENCE_PLACE: &str = "a block sequence cannot start here";
const MAPPING_PLACE: &str = "a block mapping cannot start here";

/// The tag and the anchor before a node, and where the first of them starts.
#[derive(Default)]
struct Props {
    tag: Option<(Tag, usize)>,
    anchor: Option<(String, usize)>,
    start: Option<usize>,
}

impl Props {
    fn is_empty(&self) -> bool {
        self.start.is_none()
    }
}

/// A scalar that is not resolved yet.
struct Raw {
    text: Rc<str>,
    plain: bool,
    offset: usize,
    props: Props,
}

/// A node that is read, before it is put in its place: a scalar, or a collection or an alias
/// (with the offset where it stands).
enum Item {
    Scalar(Raw),
    Node(Rc<Node>, usize),
}

struct Key {
    text: Rc<str>,
    /// A plain `<<`: the value is merged into the mapping
    merge: bool,
    offset: usize,
}

/// The entries of an open mapping.
#[derive(Default)]
struct Entries {
    list: Vec<(Key, Rc<Node>)>,
    /// The keys but `<<`, once there are more than a few
    names: HashSet<Rc<str>>,
    /// Whether there is a `<<`: it is no key of the mapping, so a quoted one is another key
    merged: bool,
}

impl Entries {
    fn contains(&self, key: &Key) -> bool {
        if key.merge {
            self.merged
        } else if self.names.is_empty() {
            let mut keys = self.list.iter().filter(|(known, _)| !known.merge);
            keys.any(|(known, _)| known.text == key.text)
        } else {
            self.names.contains(&key.text)
        }
    }

    fn push(&mut self, key: Key, value: Rc<Node>) {
        if key.merge {
            self.merged = true;
        } else if !self.names.is_empty() {
            self.names.insert(key.text.clone());
        } else if self.list.len() >= 8 {
            let keys = self.list.iter().filter(|(known, _)| !known.merge);
            self.names = keys.map(|(known, _)| known.text.clone()).collect();
            self.names.insert(key.text.clone());
        }
        self.list.push((key, value));
    }

    /// The pairs, with the mappings under `<<` in its place: a key of the mapping itself wins
    /// over a merged one, and an earlier merged mapping over a later one.
    fn finish(self) -> Vec<(Rc<str>, Rc<Node>)> {
        if !self.merged {
            let pairs = self.list.into_iter();
            return pairs.map(|(key, value)| (key.text, value)).collect();
        }
        let mut taken: HashSet<Rc<str>> = self
            .list
            .iter()
            .filter(|(key, _)| !key.merge)
            .map(|(key, _)| key.text.clone())
            .collect();
        let mut pairs = Vec::new();
        for (key, value) in self.list {
            if !key.merge {
                pairs.push((key.text, value));
                continue;
            }
            let sources = match &value.value {
                Value::Sequence(items) => items.as_slice(),
                _ => std::slice::from_ref(&value),
            };
            for source in sources {
                if let Value::Mapping(merged) = &source.value {
                    for (name, value) in merged {
                        if taken.insert(name.clone()) {
                            pairs.push((name.clone(), value.clone()));
                        }
                    }
                }
            }
        }
        pairs
    }
}

/// What an open mapping reads next.
enum MapState {
    /// A key, or the end
    Key,
    /// The node after `?`
    ExplicitKey,
    /// The `:` of an explicit key
    Colon(Key),
    Value(Key),
}

enum Kind {
    Sequence(Vec<Rc<Node>>),
    Mapping(Entries, MapState),
}

/// A block collection being read. `indent` is the column of its entries.
struct Block {
    indent: usize,
    offset: usize,
    props: Props,
    kind: Kind,
}

/// A flow collection being read. After an entry it `needs_comma`. A `pair` is the mapping of the
/// one entry `a: b` in a sequence: it has no brackets of its own.
struct Flow {
    offset: usize,
    props: Props,
    kind: Kind,
    needs_comma: bool,
    pair: bool,
}

/// Where a block node stands on its line.
#[derive(Clone, Copy, PartialEq)]
enum Place {
    /// After `---`, or at the start of a line
    Document,
    /// After `-`, `?` or the `:` of an explicit key: a collection may start on the line
    Entry,
    /// After the `:` of a key on the line: a collection starts on the next line
    Value,
}

/// The node to read next: the indentation it is in, and its place.
struct Want(isize, Place);

enum Step {
    /// A collection was opened: its first node comes next
    Open(Want),
    Done(Item),
}

/// The line of the position.
#[derive(Clone, Copy, PartialEq)]
struct Line {
    start: usize,
    /// The offset after the spaces at its start
    indented: usize,
    /// The offset after the spaces and tabs at its start
    content: usize,
}

struct Parser<'a> {
    src: &'a str,
    bytes: &'a [u8],
    pos: usize,
    line: Line,
    version: Version,
    /// The handles of the `%TAG` directives of the document
    handles: HashMap<String, String>,
    /// The anchors of the document; `None` while the node is being read
    anchors: HashMap<String, Option<Rc<Node>>>,
    blocks: Vec<Block>,
    flows: Vec<Flow>,
    nodes: usize,
}

pub(crate) fn parse(source: &str, version: Version, single: bool) -> Result<Vec<Rc<Node>>> {
    let start = if source.starts_with('\u{feff}') { 3 } else { 0 };
    let mut parser = Parser {
        src: source,
        bytes: source.as_bytes(),
        pos: start,
        line: line_at(source.as_bytes(), start),
        version,
        handles: HashMap::new(),
        anchors: HashMap::new(),
        blocks: Vec::new(),
        flows: Vec::new(),
        nodes: 0,
    };
    let control = |b: &u8| *b < b' ' && !matches!(b, b'\t' | b'\n' | b'\r');
    if let Some(i) = parser.bytes.iter().position(control) {
        let message = format!("control character U+{:04X}", parser.bytes[i]);
        return parser.fail(message, i);
    }
    parser.stream(single)
}

fn line_at(bytes: &[u8], start: usize) -> Line {
    let past = |from: usize, is: fn(&u8) -> bool| {
        from + bytes[from..].iter().take_while(|b| is(b)).count()
    };
    let indented = past(start, |&b| b == b' ');
    Line {
        start,
        indented,
        content: past(indented, |&b| is_blank(b)),
    }
}

fn is_blank(b: u8) -> bool {
    matches!(b, b' ' | b'\t')
}

fn is_break(b: u8) -> bool {
    matches!(b, b'\n' | b'\r')
}

fn is_flow_indicator(b: u8) -> bool {
    matches!(b, b',' | b'[' | b']' | b'{' | b'}')
}

/// Appends the line breaks between two lines of a folded scalar: one is a space, more are the
/// empty lines between them.
fn fold(out: &mut String, breaks: usize) {
    if breaks == 1 {
        out.push(' ');
    } else {
        push_breaks(out, breaks - 1);
    }
}

fn push_breaks(out: &mut String, count: usize) {
    out.extend(std::iter::repeat_n('\n', count));
}

impl Parser<'_> {
    fn fail<T>(&self, message: impl Into<String>, offset: usize) -> Result<T> {
        Err(Error::new(self.src, message.into(), offset))
    }

    // Characters and lines

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn at_end(&self) -> bool {
        self.pos == self.bytes.len()
    }

    fn at_break(&self) -> bool {
        self.peek().is_some_and(is_break)
    }

    /// Whether what follows `offset` separates tokens: a blank, a line break or the end.
    fn separates(&self, offset: usize) -> bool {
        let b = self.bytes.get(offset);
        b.is_none_or(|&b| is_blank(b) || is_break(b))
    }

    /// Whether the indicator `b` (`-`, `?`, `:`) is here, and not the start of a plain scalar.
    fn at_indicator(&self, b: u8, flow: bool) -> bool {
        self.peek() == Some(b)
            && (self.separates(self.pos + 1)
                || (flow && is_flow_indicator(self.bytes[self.pos + 1])))
    }

    /// Whether a document marker (`---` or `...`) is here, at the start of a line.
    fn at_marker(&self) -> bool {
        self.pos == self.line.start && self.is_marker(self.pos)
    }

    /// Whether the line that starts at `line` is one of a document marker.
    fn is_marker(&self, line: usize) -> bool {
        matches!(self.bytes.get(line..line + 3), Some(b"---" | b"...")) && self.separates(line + 3)
    }

    /// The offset after the line break at `offset`.
    fn after_break(&self, offset: usize) -> usize {
        let crlf = self.bytes[offset..].starts_with(b"\r\n");
        offset + if crlf { 2 } else { 1 }
    }

    fn skip_blanks(&mut self) {
        while self.peek().is_some_and(is_blank) {
            self.pos += 1;
        }
    }

    fn eat_break(&mut self) {
        self.pos = self.after_break(self.pos);
        self.line = line_at(self.bytes, self.pos);
    }

    /// Whether a comment starts here: a `#` at the start of a line or after a blank.
    fn at_comment(&self) -> bool {
        self.peek() == Some(b'#')
            && (self.pos == self.line.start || is_blank(self.bytes[self.pos - 1]))
    }

    /// Skips the rest of the line but its break.
    fn skip_line(&mut self) {
        while !self.at_end() && !self.at_break() {
            self.pos += 1;
        }
    }

    /// Skips blanks, comments and line breaks.
    fn skip(&mut self) {
        loop {
            self.skip_blanks();
            if self.at_comment() {
                self.skip_line();
            }
            if !self.at_break() {
                return;
            }
            self.eat_break();
        }
    }

    /// Skips a line break and the empty lines after it, to the first character of the next
    /// line; returns the number of line breaks.
    fn skip_breaks(&mut self) -> usize {
        let mut breaks = 0;
        while self.at_break() {
            self.eat_break();
            breaks += 1;
            self.skip_blanks();
        }
        breaks
    }

    /// Checks that only a comment follows on the line.
    fn end_line(&mut self) -> Result<()> {
        self.skip_blanks();
        if self.at_comment() {
            self.skip_line();
        }
        if self.at_end() || self.at_break() {
            return Ok(());
        }
        self.fail("expected the end of the line", self.pos)
    }

    /// The spaces at the start of the line.
    fn indent(&self) -> usize {
        self.line.indented - self.line.start
    }

    /// Whether the line of `pos` is indented by `n` spaces or fewer.
    fn is_outside(&self, n: isize) -> bool {
        self.indent() as isize <= n
    }

    /// Whether only blanks are before `offset` on its line (the current one).
    fn is_first(&self, offset: usize) -> bool {
        offset <= self.line.content
    }

    /// Checks that no tab is in the blanks right before `offset`, where a block collection
    /// starts or goes on.
    fn check_tabs(&self, offset: usize) -> Result<()> {
        let blanks = self.bytes[self.line.start..offset].iter().rev();
        if blanks.take_while(|&&b| is_blank(b)).any(|&b| b == b'\t') {
            return self.fail(TABS, offset);
        }
        Ok(())
    }

    // Documents

    fn stream(&mut self, single: bool) -> Result<Vec<Rc<Node>>> {
        let mut documents = Vec::new();
        // A document needs no `---` at the start and after `...`
        let mut bare = true;
        loop {
            self.skip();
            if self.at_end() {
                return Ok(documents);
            }
            if self.at_marker() && self.peek() == Some(b'.') {
                self.pos += 3;
                self.end_line()?;
                bare = true;
                continue;
            }
            let start = self.pos;
            self.handles.clear();
            let directives = bare && self.directives()?;
            if self.at_marker() && self.peek() == Some(b'-') {
                self.pos += 3;
            } else if directives {
                return self.fail("expected `---` after the directives", self.pos);
            } else if !bare {
                return self.fail("expected the end of the document", self.pos);
            }
            if single && !documents.is_empty() {
                return self.fail("expected one document but found another", start);
            }
            self.anchors.clear();
            documents.push(self.document()?);
            bare = false;
        }
    }

    /// Reads the lines that start with `%`; returns whether there was one.
    fn directives(&mut self) -> Result<bool> {
        let mut any = false;
        let mut version = false;
        while self.peek() == Some(b'%') && self.pos == self.line.start {
            any = true;
            let start = self.pos;
            self.skip_line();
            let line = &self.src[start..self.pos];
            // A comment is a word that starts with `#`
            let words: Vec<&str> = line
                .split([' ', '\t'])
                .filter(|word| !word.is_empty())
                .take_while(|word| !word.starts_with('#'))
                .collect();
            match words[..] {
                ["%YAML", number] => {
                    let minor = number.strip_prefix("1.").unwrap_or("");
                    if version || minor.is_empty() || !minor.bytes().all(|b| b.is_ascii_digit()) {
                        return self.fail("invalid `%YAML` directive", start);
                    }
                    version = true;
                }
                ["%TAG", handle, prefix] => {
                    let name = handle.strip_prefix('!').unwrap_or("?");
                    let word = name.strip_suffix('!').unwrap_or(name);
                    let ends = name.is_empty() || name.ends_with('!');
                    let known = self.handles.contains_key(handle);
                    let is_word = |b: u8| b.is_ascii_alphanumeric() || b == b'-';
                    if known || !ends || !word.bytes().all(is_word) {
                        return self.fail("invalid `%TAG` directive", start);
                    }
                    self.handles.insert(handle.into(), prefix.into());
                }
                ["%YAML" | "%TAG", ..] => {
                    return self.fail(format!("invalid `{}` directive", words[0]), start);
                }
                // The specification reserves the others: they are to be ignored
                _ => {}
            }
            self.skip();
        }
        Ok(any)
    }

    /// Reads the root node of a document and everything in it.
    fn document(&mut self) -> Result<Rc<Node>> {
        let mut want = Want(-1, Place::Document);
        loop {
            let mut item = match self.block_node(want)? {
                Step::Open(next) => {
                    want = next;
                    continue;
                }
                Step::Done(item) => item,
            };
            // Put the node in the collection it is in, and close the ones that end after it
            want = loop {
                if self.blocks.is_empty() {
                    return self.resolve(item);
                }
                self.put_in_block(item)?;
                if let Some(next) = self.next_entry()? {
                    break next;
                }
                let block = self.blocks.pop().expect("a block collection is open");
                let offset = block.offset;
                let node = self.close(block.kind, offset, block.props, false)?;
                item = Item::Node(node, offset);
            };
        }
    }

    // Nodes

    fn count(&mut self, nodes: usize, offset: usize) -> Result<()> {
        self.nodes = self.nodes.saturating_add(nodes);
        if self.nodes > MAX_NODES {
            let message = format!("more than {MAX_NODES} nodes, aliases counted as copies");
            return self.fail(message, offset);
        }
        Ok(())
    }

    /// Checks that `levels` more collections may be open.
    fn check_depth(&self, levels: usize, offset: usize) -> Result<()> {
        if self.blocks.len() + self.flows.len() + levels > MAX_DEPTH {
            let message = format!("maximum nesting depth of {MAX_DEPTH} exceeded");
            return self.fail(message, offset);
        }
        Ok(())
    }

    /// Marks the anchor of a collection as one being read, so that an alias in it is an error.
    fn declare(&mut self, props: &Props) {
        if let Some((name, _)) = &props.anchor {
            self.anchors.insert(name.clone(), None);
        }
    }

    fn resolve(&mut self, item: Item) -> Result<Rc<Node>> {
        match item {
            Item::Node(node, _) => Ok(node),
            Item::Scalar(raw) => {
                self.count(1, raw.offset)?;
                self.scalar(raw)
            }
        }
    }

    fn scalar(&mut self, raw: Raw) -> Result<Rc<Node>> {
        let tag = raw.props.tag;
        let resolved = resolve::scalar(&raw.text, raw.plain, tag.map(|t| t.0), self.version);
        let value = match resolved {
            Ok(value) => value,
            Err(message) => return self.fail(message, raw.offset),
        };
        let node = Rc::new(Node {
            value,
            offset: raw.offset,
            text: raw.text,
            flow: false,
            size: 1,
            height: 0,
        });
        if let Some((name, _)) = raw.props.anchor {
            self.anchors.insert(name, Some(node.clone()));
        }
        Ok(node)
    }

    fn key(&mut self, item: Item) -> Result<Key> {
        let key = match item {
            Item::Node(node, offset) => {
                if node.height > 0 {
                    return self.fail("a mapping key must be a scalar", offset);
                }
                Key {
                    text: node.text.clone(),
                    merge: false,
                    offset,
                }
            }
            Item::Scalar(raw) => {
                if let Some((tag @ (Tag::Seq | Tag::Map), offset)) = raw.props.tag {
                    let message = format!("the tag `{}` is not for a scalar", tag.name());
                    return self.fail(message, offset);
                }
                let key = Key {
                    text: raw.text.clone(),
                    merge: raw.plain && raw.props.tag.is_none() && *raw.text == *"<<",
                    offset: raw.offset,
                };
                // The value is that of the aliases, and checks the tag
                if !raw.props.is_empty() {
                    self.scalar(raw)?;
                }
                key
            }
        };
        Ok(key)
    }

    /// The node of a collection that ends.
    fn close(&mut self, kind: Kind, offset: usize, props: Props, flow: bool) -> Result<Rc<Node>> {
        self.count(1, offset)?;
        let (value, tag) = match kind {
            Kind::Sequence(items) => (Value::Sequence(items), Tag::Seq),
            Kind::Mapping(mut entries, state) => {
                if let MapState::Colon(key) = state {
                    let null = self.null(key.offset)?;
                    self.add(&mut entries, key, null)?;
                }
                (Value::Mapping(entries.finish()), Tag::Map)
            }
        };
        if let Some((found, at)) = props.tag
            && found != tag
            && found != Tag::NonSpecific
        {
            let kind = if tag == Tag::Seq {
                "sequence"
            } else {
                "mapping"
            };
            let message = format!("the tag `{}` is not for a {kind}", found.name());
            return self.fail(message, at);
        }
        let (mut size, mut height) = (1, 0);
        let mut include = |node: &Node| {
            size = usize::saturating_add(size, node.size);
            height = height.max(node.height);
        };
        match &value {
            Value::Mapping(pairs) => pairs.iter().for_each(|(_, node)| include(node)),
            Value::Sequence(items) => items.iter().for_each(|node| include(node)),
            _ => {}
        }
        let node = Rc::new(Node {
            value,
            offset,
            text: "".into(),
            flow,
            size,
            height: height + 1,
        });
        // The same name again in the collection is a later anchor, which stays
        if let Some((name, _)) = props.anchor
            && let Some(anchored @ None) = self.anchors.get_mut(&name)
        {
            *anchored = Some(node.clone());
        }
        Ok(node)
    }

    fn null(&mut self, offset: usize) -> Result<Rc<Node>> {
        self.count(1, offset)?;
        Ok(Rc::new(Node::null(offset)))
    }

    fn check_new(&self, entries: &Entries, key: &Key) -> Result<()> {
        if entries.contains(key) {
            return self.fail(format!("key `{}` is already defined", key.text), key.offset);
        }
        Ok(())
    }

    fn add(&self, entries: &mut Entries, key: Key, value: Rc<Node>) -> Result<()> {
        self.check_new(entries, &key)?;
        if key.merge {
            let is_mapping = |node: &Rc<Node>| matches!(node.value, Value::Mapping(_));
            let fits = match &value.value {
                Value::Sequence(items) => items.iter().all(is_mapping),
                _ => is_mapping(&value),
            };
            if !fits {
                let message = "the value of `<<` must be a mapping or a sequence of mappings";
                return self.fail(message, key.offset);
            }
        }
        entries.push(key, value);
        Ok(())
    }

    /// Joins the properties of one node written on two lines.
    fn join(&self, outer: Props, inner: Props) -> Result<Props> {
        if let (Some(_), Some((_, offset))) = (&outer.tag, &inner.tag) {
            return self.fail("a node cannot have two tags", *offset);
        }
        if let (Some(_), Some((_, offset))) = (&outer.anchor, &inner.anchor) {
            return self.fail("a node cannot have two anchors", *offset);
        }
        Ok(Props {
            tag: outer.tag.or(inner.tag),
            anchor: outer.anchor.or(inner.anchor),
            start: outer.start.or(inner.start),
        })
    }

    /// Reads one tag or anchor, at its `!` or `&`, into `props`.
    fn property(&mut self, props: &mut Props, flow: bool) -> Result<()> {
        let start = self.pos;
        let read = if self.peek() == Some(b'&') {
            Props {
                anchor: Some((self.name()?.to_string(), start)),
                start: Some(start),
                ..Props::default()
            }
        } else {
            Props {
                tag: Some((self.tag()?, start)),
                start: Some(start),
                ..Props::default()
            }
        };
        *props = self.join(std::mem::take(props), read)?;
        if self.separates(self.pos) || (flow && is_flow_indicator(self.bytes[self.pos])) {
            return Ok(());
        }
        self.fail("expected a space after the tag or the anchor", self.pos)
    }

    /// The text from here to a blank, a line break or a flow indicator.
    fn word(&mut self) -> &str {
        let start = self.pos;
        while !self.separates(self.pos) && !is_flow_indicator(self.bytes[self.pos]) {
            self.pos += 1;
        }
        &self.src[start..self.pos]
    }

    /// Reads the name of an anchor or an alias, at its `&` or `*`.
    fn name(&mut self) -> Result<&str> {
        let start = self.pos;
        self.pos += 1;
        if self.word().is_empty() {
            return self.fail("expected a name after `&` or `*`", start);
        }
        Ok(&self.src[start + 1..self.pos])
    }

    fn tag(&mut self) -> Result<Tag> {
        let start = self.pos;
        let mut full = None;
        if self.bytes[start..].starts_with(b"!<") {
            while !self.separates(self.pos) && self.bytes[self.pos] != b'>' {
                self.pos += 1;
            }
            if self.peek() != Some(b'>') {
                return self.fail("expected `>` at the end of the tag", self.pos);
            }
            full = Some(self.src[start + 2..self.pos].to_string());
            self.pos += 1;
        } else {
            self.word();
        }
        let written = &self.src[start..self.pos];
        if written == "!" {
            return Ok(Tag::NonSpecific);
        }
        let full = match full {
            Some(full) => full,
            None => {
                // `!name`, `!!name` or `!handle!name`
                let end = written[1..].find('!').map_or(1, |i| i + 2);
                let (handle, name) = written.split_at(end);
                let prefix = match (self.handles.get(handle), handle) {
                    (Some(prefix), _) => prefix,
                    (None, "!") => "!",
                    (None, "!!") => "tag:yaml.org,2002:",
                    _ => return self.fail(format!("unknown tag handle `{handle}`"), start),
                };
                format!("{prefix}{name}")
            }
        };
        match Tag::standard(&full) {
            Some(tag) => Ok(tag),
            None => self.fail(format!("unsupported tag `{written}`"), start),
        }
    }

    /// Reads an alias, at its `*`: the node of its anchor.
    fn alias(&mut self, props: &Props) -> Result<Item> {
        let start = self.pos;
        let name = self.name()?.to_string();
        if let Some(offset) = props.start {
            return self.fail("an alias cannot have a tag or an anchor", offset);
        }
        let node = match self.anchors.get(&name) {
            Some(Some(node)) => node.clone(),
            Some(None) => {
                let message = format!("alias `{name}` refers to a node that contains it");
                return self.fail(message, start);
            }
            None => return self.fail(format!("unknown anchor `{name}`"), start),
        };
        self.count(node.size, start)?;
        self.check_depth(node.height, start)?;
        Ok(Item::Node(node, start))
    }

    // Block styles

    /// Whether the node that would start here is empty: the end of the document, or a line that
    /// belongs to a collection outside.
    fn is_missing(&self, n: isize) -> Result<bool> {
        if self.at_end() {
            return Ok(true);
        }
        if !self.is_first(self.pos) {
            return Ok(false);
        }
        if self.at_marker() {
            return Ok(true);
        }
        if !self.is_outside(n) {
            return Ok(false);
        }
        self.check_tabs(self.pos)?;
        // The entries of a sequence that is the value of a key may be as far left as the key
        let in_mapping = matches!(self.blocks.last(), Some(block)
            if matches!(block.kind, Kind::Mapping(..)));
        let is_entry = self.indent() as isize == n && self.at_indicator(b'-', false);
        Ok(!(in_mapping && is_entry))
    }

    /// Reads a node, or opens the block collection that starts here.
    fn block_node(&mut self, Want(n, place): Want) -> Result<Step> {
        let entry = self.pos;
        // The properties on lines before the one of the content are of the node itself; those
        // on its line are of the first key when the content is a mapping
        let mut outer = Props::default();
        let mut own = Props::default();
        let mut own_line = self.line.start;
        loop {
            self.skip();
            if own_line != self.line.start {
                outer = self.join(outer, std::mem::take(&mut own))?;
                own_line = self.line.start;
            }
            if self.is_missing(n)? {
                return Ok(Step::Done(Item::Scalar(Raw {
                    text: "".into(),
                    plain: true,
                    offset: outer.start.or(own.start).unwrap_or(entry),
                    props: self.join(outer, own)?,
                })));
            }
            if !matches!(self.peek(), Some(b'&' | b'!')) {
                break;
            }
            self.property(&mut own, false)?;
        }

        let start = own.start.unwrap_or(self.pos);
        let column = start - self.line.start;
        let may_open = place == Place::Entry || self.is_first(start);
        if self.at_indicator(b'-', false) {
            if !may_open || !own.is_empty() {
                return self.fail(SEQUENCE_PLACE, self.pos);
            }
            self.declare(&outer);
            self.open_block(column, start, outer, Kind::Sequence(Vec::new()))?;
            self.pos += 1;
            return Ok(Step::Open(Want(column as isize, Place::Entry)));
        }
        if self.at_indicator(b'?', false) {
            if !may_open || !own.is_empty() {
                return self.fail(MAPPING_PLACE, self.pos);
            }
            self.declare(&outer);
            let kind = Kind::Mapping(Entries::default(), MapState::ExplicitKey);
            self.open_block(column, start, outer, kind)?;
            self.pos += 1;
            return Ok(Step::Open(Want(column as isize, Place::Entry)));
        }
        if matches!(self.peek(), Some(b'|' | b'>')) {
            let props = self.join(outer, own)?;
            let offset = self.pos;
            let text = self.block_scalar(n)?.into();
            return Ok(Step::Done(Item::Scalar(Raw {
                text,
                plain: false,
                offset,
                props,
            })));
        }

        let line = self.line.start;
        let first = self.pos;
        // A collection in brackets cannot be a key: its properties are its own
        if matches!(self.peek(), Some(b'[' | b'{')) {
            let props = self.join(outer, own)?;
            let node = self.flow(n, props)?;
            if self.line.start == line && self.key_colon().is_some() {
                return self.fail("a mapping key must be a scalar", first);
            }
            self.end_line()?;
            return Ok(Step::Done(Item::Node(node, first)));
        }
        let item = self.line_item(n, own)?;
        if self.line.start == line
            && let Some(colon) = self.key_colon()
        {
            if !may_open {
                return self.fail(MAPPING_PLACE, colon);
            }
            self.check_tabs(start)?;
            // Before the anchor of its first key
            self.declare(&outer);
            let key = self.key(item)?;
            self.pos = colon + 1;
            let kind = Kind::Mapping(Entries::default(), MapState::Value(key));
            self.open_block(column, start, outer, kind)?;
            return Ok(Step::Open(Want(column as isize, Place::Value)));
        }
        let item = match item {
            Item::Scalar(mut raw) => {
                raw.props = self.join(outer, raw.props)?;
                if raw.plain {
                    raw.text = self.plain_rest(&raw.text, n, false)?;
                }
                Item::Scalar(raw)
            }
            Item::Node(node, offset) => {
                if let Some(offset) = outer.start {
                    return self.fail("an alias cannot have a tag or an anchor", offset);
                }
                Item::Node(node, offset)
            }
        };
        self.end_line()?;
        Ok(Step::Done(item))
    }

    fn open_block(&mut self, indent: usize, offset: usize, props: Props, kind: Kind) -> Result<()> {
        self.check_tabs(offset)?;
        self.check_depth(1, offset)?;
        self.blocks.push(Block {
            indent,
            offset,
            props,
            kind,
        });
        Ok(())
    }

    /// The offset of the `:` that makes what was just read on the line a key.
    fn key_colon(&self) -> Option<usize> {
        let blanks = self.bytes[self.pos..].iter().take_while(|&&b| is_blank(b));
        let colon = self.pos + blanks.count();
        (self.bytes.get(colon) == Some(&b':') && self.separates(colon + 1)).then_some(colon)
    }

    /// Reads what may be a key on the line: an alias, a quoted scalar, or the first line of a
    /// plain one (empty at a `:`).
    fn line_item(&mut self, n: isize, props: Props) -> Result<Item> {
        let offset = self.pos;
        let (text, plain) = match self.peek() {
            Some(b'*') => return self.alias(&props),
            Some(quote @ (b'"' | b'\'')) => (self.quoted(quote, n)?.into(), false),
            Some(b':') if self.separates(self.pos + 1) => ("".into(), true),
            _ => {
                self.check_plain(false)?;
                (self.plain_line(false).into(), true)
            }
        };
        Ok(Item::Scalar(Raw {
            text,
            plain,
            offset,
            props,
        }))
    }

    fn put_in_block(&mut self, item: Item) -> Result<()> {
        let mut block = self.blocks.pop().expect("a block collection is open");
        block.kind = match block.kind {
            Kind::Sequence(mut items) => {
                items.push(self.resolve(item)?);
                Kind::Sequence(items)
            }
            Kind::Mapping(entries, MapState::ExplicitKey) => {
                let key = self.key(item)?;
                self.check_new(&entries, &key)?;
                Kind::Mapping(entries, MapState::Colon(key))
            }
            Kind::Mapping(mut entries, MapState::Value(key)) => {
                // Before the value, whose own errors come later in the source
                self.check_new(&entries, &key)?;
                let value = self.resolve(item)?;
                self.add(&mut entries, key, value)?;
                Kind::Mapping(entries, MapState::Key)
            }
            Kind::Mapping(_, MapState::Key | MapState::Colon(_)) => {
                unreachable!("a node is read only after `?` and `:`")
            }
        };
        self.blocks.push(block);
        Ok(())
    }

    /// Goes to the next entry of the innermost block collection; `None` when it ends.
    fn next_entry(&mut self) -> Result<Option<Want>> {
        self.skip();
        if self.at_end() || self.at_marker() {
            return Ok(None);
        }
        self.check_tabs(self.pos)?;
        let block = self.blocks.last().expect("a block collection is open");
        let n = block.indent;
        let column = self.pos - self.line.start;
        if column > n {
            return self.fail(
                "the line is indented more than the collection it is in",
                self.pos,
            );
        }
        if column < n {
            return Ok(None);
        }
        let want = |place| Ok(Some(Want(n as isize, place)));
        if matches!(block.kind, Kind::Sequence(_)) {
            if !self.at_indicator(b'-', false) {
                return Ok(None);
            }
            self.pos += 1;
            return want(Place::Entry);
        }
        let mut block = self.blocks.pop().expect("a block collection is open");
        let Kind::Mapping(mut entries, state) = block.kind else {
            unreachable!("a sequence was handled above")
        };
        let place;
        let state = match state {
            MapState::Colon(key) if self.at_indicator(b':', false) => {
                self.pos += 1;
                place = Place::Entry;
                MapState::Value(key)
            }
            state => {
                if let MapState::Colon(key) = state {
                    let null = self.null(key.offset)?;
                    self.add(&mut entries, key, null)?;
                }
                if self.at_indicator(b'?', false) {
                    self.pos += 1;
                    place = Place::Entry;
                    MapState::ExplicitKey
                } else {
                    let key = self.line_key(n as isize)?;
                    self.check_new(&entries, &key)?;
                    place = Place::Value;
                    MapState::Value(key)
                }
            }
        };
        block.kind = Kind::Mapping(entries, state);
        self.blocks.push(block);
        want(place)
    }

    /// Reads a key and its `:` on the line.
    fn line_key(&mut self, n: isize) -> Result<Key> {
        let line = self.line.start;
        let start = self.pos;
        let mut props = Props::default();
        while matches!(self.peek(), Some(b'&' | b'!')) {
            self.property(&mut props, false)?;
            self.skip_blanks();
        }
        if self.at_indicator(b'-', false) {
            return self.fail("expected a key but found an entry of a sequence", self.pos);
        }
        let item = if matches!(self.peek(), Some(b'[' | b'{')) {
            Item::Node(self.flow(n, props)?, start)
        } else {
            self.line_item(n, props)?
        };
        match self.key_colon() {
            Some(colon) if self.line.start == line => {
                self.pos = colon + 1;
                self.key(item)
            }
            _ => self.fail("expected a key and `:`", start),
        }
    }

    /// Reads a literal (`|`) or folded (`>`) scalar, to the start of the line after it.
    fn block_scalar(&mut self, n: isize) -> Result<String> {
        let folded = self.peek() == Some(b'>');
        self.pos += 1;
        let (mut digit, mut chomp) = (None, None);
        while let Some(b) = self.peek() {
            match b {
                b'1'..=b'9' if digit.is_none() => digit = Some(usize::from(b - b'0')),
                b'+' | b'-' if chomp.is_none() => chomp = Some(b),
                _ => break,
            }
            self.pos += 1;
        }
        if !self.separates(self.pos) {
            return self.fail("invalid header of a block scalar", self.pos);
        }
        self.end_line()?;
        if self.at_break() {
            self.eat_break();
        }
        let indent = match digit {
            Some(digit) => n.max(0) as usize + digit,
            None => self.detect_indent(n)?,
        };

        let mut out = String::new();
        // The line breaks since the last line with a content
        let mut breaks = 0;
        let mut any = false;
        let mut was_deeper = false;
        while !self.at_end() && !(indent == 0 && self.at_marker()) {
            let spaces = self.indent().min(indent);
            let start = self.line.start + spaces;
            match self.bytes.get(start) {
                Some(&b) if is_break(b) => {
                    self.pos = start;
                    self.eat_break();
                    breaks += 1;
                    continue;
                }
                Some(_) if spaces == indent => {}
                Some(_) => break,
                // The end of the input ends a line of blanks too
                None => {
                    self.pos = start;
                    breaks += usize::from(spaces > 0);
                    break;
                }
            }
            self.pos = start;
            self.skip_line();
            // The breaks around a line that starts with a blank are not folded
            let deeper = is_blank(self.bytes[start]);
            if folded && any && !deeper && !was_deeper {
                fold(&mut out, breaks);
            } else {
                push_breaks(&mut out, breaks);
            }
            out.push_str(&self.src[start..self.pos]);
            was_deeper = deeper;
            any = true;
            // The end of the input ends the last line as a line break does
            breaks = 1;
            if self.at_break() {
                self.eat_break();
            }
        }
        match chomp {
            Some(b'-') => {}
            Some(_) => push_breaks(&mut out, breaks),
            None => push_breaks(&mut out, usize::from(any && breaks > 0)),
        }
        Ok(out)
    }

    /// The indentation of a block scalar: that of its first line that is not empty.
    fn detect_indent(&self, n: isize) -> Result<usize> {
        let least = (n + 1) as usize;
        let mut line = self.pos;
        let mut deepest = (0, line);
        loop {
            let rest = &self.bytes[line..];
            let spaces = rest.iter().take_while(|&&b| b == b' ').count();
            match rest.get(spaces) {
                Some(&b) if is_break(b) => {
                    if spaces > deepest.0 {
                        deepest = (spaces, line + spaces);
                    }
                    line = self.after_break(line + spaces);
                }
                Some(_) if spaces >= least && !self.is_marker(line) => {
                    if deepest.0 > spaces {
                        let message = "an empty line is indented more than the first line of the block scalar";
                        return self.fail(message, deepest.1);
                    }
                    return Ok(spaces);
                }
                Some(_) => return Ok(least.max(deepest.0)),
                // The blanks at the end of the input are an empty line
                None => return Ok(least.max(deepest.0).max(spaces)),
            }
        }
    }

    // Scalars on lines and in flow collections

    /// Checks that a plain scalar may start here.
    fn check_plain(&self, flow: bool) -> Result<()> {
        // The caller finds what is missing at the end of the input
        let Some(b) = self.peek() else {
            return Ok(());
        };
        let refused = match b {
            b'-' | b'?' | b':' => self.at_indicator(b, flow),
            b'#' | b'&' | b'*' | b'!' | b'|' | b'>' | b'\'' | b'"' | b'%' | b'@' | b'`' => true,
            _ => is_flow_indicator(b),
        };
        if refused {
            let message = format!("a plain scalar cannot start with `{}`", char::from(b));
            return self.fail(message, self.pos);
        }
        Ok(())
    }

    /// Reads a plain scalar to the end of the line, without the blanks at its end.
    fn plain_line(&mut self, flow: bool) -> &str {
        let start = self.pos;
        let mut end = start;
        while let Some(b) = self.peek() {
            if is_break(b)
                || (b == b':' && self.at_indicator(b, flow))
                || self.at_comment()
                || (flow && is_flow_indicator(b))
            {
                break;
            }
            self.pos += 1;
            if !is_blank(b) {
                end = self.pos;
            }
        }
        self.pos = end;
        &self.src[start..end]
    }

    /// Reads the lines a plain scalar goes on for, after its `first` one.
    fn plain_rest(&mut self, first: &str, n: isize, flow: bool) -> Result<Rc<str>> {
        let mut out = String::new();
        loop {
            let (end, line) = (self.pos, self.line);
            self.skip_blanks();
            let breaks = self.skip_breaks();
            let start = self.pos;
            let goes_on = breaks > 0
                && !self.at_end()
                && !self.at_marker()
                && !self.at_comment()
                && !self.is_outside(n)
                && !self.plain_line(flow).is_empty();
            if !goes_on {
                (self.pos, self.line) = (end, line);
                return Ok(if out.is_empty() { first } else { &out }.into());
            }
            if !flow && self.key_colon().is_some() {
                let message = "a key cannot be on a line that goes on with the value above";
                return self.fail(message, start);
            }
            if out.is_empty() {
                out.push_str(first);
            }
            fold(&mut out, breaks);
            out.push_str(&self.src[start..self.pos]);
        }
    }

    /// Reads a scalar in quotes, at the opening one.
    fn quoted(&mut self, quote: u8, n: isize) -> Result<String> {
        let start = self.pos;
        self.pos += 1;
        let mut out = String::new();
        // The length of `out` without the blanks that a line break after them removes
        let mut kept = 0;
        loop {
            let Some(b) = self.peek() else {
                return self.fail("unterminated quoted scalar", start);
            };
            if b == quote {
                self.pos += 1;
                if quote == b'"' || self.peek() != Some(b'\'') {
                    return Ok(out);
                }
                out.push('\'');
                self.pos += 1;
            } else if is_break(b) {
                out.truncate(kept);
                let breaks = self.quoted_break(start, n)?;
                fold(&mut out, breaks);
            } else if b == b'\\' && quote == b'"' {
                self.pos += 1;
                if self.at_break() {
                    let breaks = self.quoted_break(start, n)?;
                    push_breaks(&mut out, breaks - 1);
                } else {
                    let c = self.escape()?;
                    out.push(c);
                }
            } else {
                let from = self.pos;
                let blank = is_blank(b);
                while self.peek().is_some_and(|b| {
                    is_blank(b) == blank && !is_break(b) && b != quote && b != b'\\'
                }) {
                    self.pos += 1;
                }
                // A backslash in single quotes
                if self.pos == from {
                    self.pos += 1;
                }
                out.push_str(&self.src[from..self.pos]);
                if blank {
                    continue;
                }
            }
            kept = out.len();
        }
    }

    /// Goes over a line break in a quoted scalar; returns the number of line breaks.
    fn quoted_break(&mut self, start: usize, n: isize) -> Result<usize> {
        let breaks = self.skip_breaks();
        if self.at_end() || self.at_marker() {
            return self.fail("unterminated quoted scalar", start);
        }
        if self.is_outside(n) {
            return self.fail(
                "the line of the quoted scalar is not indented enough",
                self.pos,
            );
        }
        Ok(breaks)
    }

    /// Reads an escape sequence after its backslash.
    fn escape(&mut self) -> Result<char> {
        let start = self.pos - 1;
        let Some(b) = self.peek() else {
            return self.fail("unterminated escape sequence", start);
        };
        self.pos += 1;
        let c = match b {
            b'0' => '\0',
            b'a' => '\u{7}',
            b'b' => '\u{8}',
            b't' | b'\t' => '\t',
            b'n' => '\n',
            b'v' => '\u{b}',
            b'f' => '\u{c}',
            b'r' => '\r',
            b'e' => '\u{1b}',
            b' ' | b'"' | b'/' | b'\\' => char::from(b),
            b'N' => '\u{85}',
            b'_' => '\u{a0}',
            b'L' => '\u{2028}',
            b'P' => '\u{2029}',
            b'x' => return self.code_point(start, 2),
            b'u' => return self.code_point(start, 4),
            b'U' => return self.code_point(start, 8),
            _ => return self.fail("invalid escape sequence", start),
        };
        Ok(c)
    }

    fn hex(&mut self, digits: usize) -> Option<u32> {
        let text = self.bytes.get(self.pos..self.pos + digits)?;
        if !text.iter().all(u8::is_ascii_hexdigit) {
            return None;
        }
        let code = u32::from_str_radix(&self.src[self.pos..self.pos + digits], 16).ok()?;
        self.pos += digits;
        Some(code)
    }

    fn code_point(&mut self, start: usize, digits: usize) -> Result<char> {
        let mut code = self.hex(digits);
        // The surrogate pairs of JSON
        if let Some(high @ 0xD800..=0xDBFF) = code
            && digits == 4
            && self.bytes[self.pos..].starts_with(b"\\u")
        {
            self.pos += 2;
            code = match self.hex(4) {
                Some(low @ 0xDC00..=0xDFFF) => {
                    Some(0x10000 + ((high - 0xD800) << 10) + (low - 0xDC00))
                }
                _ => None,
            };
        }
        match code.and_then(char::from_u32) {
            Some(c) => Ok(c),
            None => self.fail("invalid escape sequence", start),
        }
    }

    // Flow styles

    /// Skips blanks, comments and line breaks in a flow collection. Its lines are indented like
    /// those of any node, but the closing bracket may be as far left as the collection outside.
    fn skip_in_flow(&mut self, n: isize) -> Result<()> {
        self.skip();
        if self.at_end() || self.at_marker() {
            let open = self.flows.first().expect("a flow collection is open");
            return self.fail("unterminated flow collection", open.offset);
        }
        if !self.is_first(self.pos) || !self.is_outside(n) {
            return Ok(());
        }
        let closes = matches!(self.peek(), Some(b']' | b'}'));
        if closes && self.indent() as isize == n {
            return Ok(());
        }
        self.check_tabs(self.pos)?;
        self.fail(
            "the line of the flow collection is not indented enough",
            self.pos,
        )
    }

    fn open_flow(&mut self, offset: usize, props: Props, kind: Kind, pair: bool) -> Result<()> {
        self.check_depth(1, offset)?;
        self.declare(&props);
        self.flows.push(Flow {
            offset,
            props,
            kind,
            needs_comma: false,
            pair,
        });
        Ok(())
    }

    /// Reads a flow collection, at its opening bracket, and everything in it.
    fn flow(&mut self, n: isize, props: Props) -> Result<Rc<Node>> {
        self.open_bracket(props)?;
        loop {
            self.skip_in_flow(n)?;
            let b = self.bytes[self.pos];
            let question = self.at_indicator(b'?', true);
            let top = self.flows.last_mut().expect("a flow collection is open");
            let (closer, name) = match top.kind {
                Kind::Sequence(_) => (b']', "sequence"),
                Kind::Mapping(..) => (b'}', "mapping"),
            };
            // A value may be missing before the bracket or the comma after it
            let in_entry = matches!(
                top.kind,
                Kind::Mapping(_, MapState::ExplicitKey | MapState::Value(_))
            );
            if !in_entry {
                if b == closer {
                    self.pos += 1;
                    let top = self.flows.pop().expect("a flow collection is open");
                    let offset = top.offset;
                    let node = self.close(top.kind, offset, top.props, true)?;
                    if self.flows.is_empty() {
                        return Ok(node);
                    }
                    self.put_in_flow(Item::Node(node, offset), offset, true, n)?;
                    continue;
                }
                if top.needs_comma {
                    if b != b',' {
                        let closer = char::from(closer);
                        let message = format!("expected `,` or `{closer}` in a flow {name}");
                        return self.fail(message, self.pos);
                    }
                    top.needs_comma = false;
                    self.pos += 1;
                    continue;
                }
                if b == b',' {
                    return self.fail("expected an entry before `,`", self.pos);
                }
                if question {
                    let offset = self.pos;
                    self.pos += 1;
                    match &mut top.kind {
                        Kind::Mapping(_, state) => *state = MapState::ExplicitKey,
                        Kind::Sequence(_) => {
                            let kind = Kind::Mapping(Entries::default(), MapState::ExplicitKey);
                            self.open_flow(offset, Props::default(), kind, true)?;
                        }
                    }
                    continue;
                }
            }
            self.flow_node(n)?;
        }
    }

    fn open_bracket(&mut self, props: Props) -> Result<()> {
        let kind = if self.peek() == Some(b'[') {
            Kind::Sequence(Vec::new())
        } else {
            Kind::Mapping(Entries::default(), MapState::Key)
        };
        self.open_flow(self.pos, props, kind, false)?;
        self.pos += 1;
        Ok(())
    }

    /// Reads a node in a flow collection and puts it in its place, or opens the collection that
    /// starts here.
    fn flow_node(&mut self, n: isize) -> Result<()> {
        let start = self.pos;
        let mut props = Props::default();
        while matches!(self.peek(), Some(b'&' | b'!')) {
            self.property(&mut props, true)?;
            self.skip_in_flow(n)?;
        }
        let offset = self.pos;
        let b = self.bytes[offset];
        let (text, plain) = match b {
            b'[' | b'{' => return self.open_bracket(props),
            b'*' => {
                let item = self.alias(&props)?;
                return self.put_in_flow(item, start, false, n);
            }
            b'"' | b'\'' => (self.quoted(b, n)?.into(), false),
            b',' | b']' | b'}' => ("".into(), true),
            b':' if self.at_indicator(b, true) => ("".into(), true),
            _ => {
                self.check_plain(true)?;
                let first = self.plain_line(true).to_string();
                (self.plain_rest(&first, n, true)?, true)
            }
        };
        let raw = Raw {
            text,
            plain,
            offset,
            props,
        };
        self.put_in_flow(Item::Scalar(raw), start, !plain, n)
    }

    /// Puts a node that started at `start` in the innermost flow collection. After a key that
    /// ends with a quote or a bracket (`closed`), the `:` needs no space after it.
    fn put_in_flow(&mut self, item: Item, start: usize, closed: bool, n: isize) -> Result<()> {
        self.skip_in_flow(n)?;
        let colon = self.at_indicator(b':', true) || (closed && self.peek() == Some(b':'));
        let mut top = self.flows.pop().expect("a flow collection is open");
        top.needs_comma = true;
        top.kind = match top.kind {
            Kind::Sequence(items) if colon => {
                if start < self.line.start {
                    return self.fail("a key in a flow sequence must be on one line", start);
                }
                let key = self.key(item)?;
                self.pos += 1;
                top.kind = Kind::Sequence(items);
                self.flows.push(top);
                let kind = Kind::Mapping(Entries::default(), MapState::Value(key));
                return self.open_flow(start, Props::default(), kind, true);
            }
            Kind::Sequence(mut items) => {
                items.push(self.resolve(item)?);
                Kind::Sequence(items)
            }
            Kind::Mapping(mut entries, MapState::Value(key)) => {
                let value = self.resolve(item)?;
                self.add(&mut entries, key, value)?;
                Kind::Mapping(entries, MapState::Key)
            }
            Kind::Mapping(mut entries, _) => {
                let key = self.key(item)?;
                self.check_new(&entries, &key)?;
                if colon {
                    self.pos += 1;
                    top.needs_comma = false;
                    top.kind = Kind::Mapping(entries, MapState::Value(key));
                    self.flows.push(top);
                    return Ok(());
                }
                let null = self.null(key.offset)?;
                self.add(&mut entries, key, null)?;
                Kind::Mapping(entries, MapState::Key)
            }
        };
        if !top.pair {
            self.flows.push(top);
            return Ok(());
        }
        // The one entry of a pair is complete: the pair is an entry of its sequence
        let node = self.close(top.kind, top.offset, top.props, true)?;
        let outer = self.flows.last_mut().expect("a pair is in a sequence");
        outer.needs_comma = true;
        if let Kind::Sequence(items) = &mut outer.kind {
            items.push(node);
        }
        Ok(())
    }
}
