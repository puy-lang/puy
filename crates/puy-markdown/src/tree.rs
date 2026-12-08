//! The parsed document: nodes in one array, linked to their parent and siblings.
//! Every walk over the tree uses an explicit stack, never Rust recursion.

/// The index of a node in its [`Document`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct NodeId(u32);

impl NodeId {
    pub(crate) fn index(self) -> usize {
        self.0 as usize
    }

    pub(crate) fn from_index(index: usize) -> Self {
        NodeId(u32::try_from(index).expect("node indexes fit in 32 bits"))
    }
}

/// Whether a list is a bullet list or an ordered one, with its marker.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListKind {
    /// `-`, `+` or `*`.
    Bullet(u8),
    /// The start number and the delimiter after the number (`.` or `)`).
    Ordered { start: u32, delimiter: u8 },
}

/// The alignment of a table column, from the colons of its delimiter row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Alignment {
    /// No colon (`---`).
    None,
    /// `:--`.
    Left,
    /// `:-:`.
    Center,
    /// `--:`.
    Right,
}

/// What a node is. Blocks come first, then inlines.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum NodeKind {
    Document,
    BlockQuote,
    /// A list; its children are [`NodeKind::Item`]s. A tight list writes the paragraphs of
    /// its items without `<p>`.
    List {
        kind: ListKind,
        tight: bool,
    },
    Item,
    /// A fenced (`info` is the info string, possibly empty) or indented code block.
    CodeBlock {
        fenced: bool,
        info: String,
        literal: String,
    },
    /// A block of raw HTML, with its lines and their line endings.
    HtmlBlock {
        literal: String,
    },
    Paragraph,
    Heading {
        level: u8,
        setext: bool,
    },
    ThematicBreak,
    /// A GFM table, with the alignment of each column. Its children are
    /// [`NodeKind::TableRow`]s, the header row first.
    Table {
        alignments: Vec<Alignment>,
    },
    /// A row of a table; its children are [`NodeKind::TableCell`]s, as many as the table has
    /// columns.
    TableRow {
        header: bool,
    },
    /// A cell of a table, holding inlines.
    TableCell {
        header: bool,
        alignment: Alignment,
    },
    Text(String),
    SoftBreak,
    HardBreak,
    Code(String),
    HtmlInline(String),
    /// Emphasis, with the delimiter character (`*` or `_`).
    Emph(u8),
    /// Strong emphasis, with the delimiter character (`*` or `_`).
    Strong(u8),
    /// GFM strikethrough, with the number of tildes around it (1 or 2).
    Strikethrough(u8),
    /// The checkbox of a GFM task list item, the first inline of the item's first paragraph.
    TaskCheckbox {
        checked: bool,
    },
    Link {
        url: String,
        title: String,
    },
    Image {
        url: String,
        title: String,
    },
}

/// The index that stands for no node in [`Links`].
const NONE: u32 = u32::MAX;

/// How a node is linked to its parent and siblings, by index in its array ([`NONE`] for
/// none). Four bytes a link, so that inputs made of many small inlines stay small.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Links {
    parent: u32,
    first_child: u32,
    last_child: u32,
    prev: u32,
    next: u32,
}

fn some(index: u32) -> Option<u32> {
    (index != NONE).then_some(index)
}

fn index_of(id: Option<u32>) -> u32 {
    id.unwrap_or(NONE)
}

impl Links {
    pub(crate) const UNLINKED: Links = Links {
        parent: NONE,
        first_child: NONE,
        last_child: NONE,
        prev: NONE,
        next: NONE,
    };

    pub(crate) fn parent(&self) -> Option<u32> {
        some(self.parent)
    }

    pub(crate) fn first_child(&self) -> Option<u32> {
        some(self.first_child)
    }

    pub(crate) fn last_child(&self) -> Option<u32> {
        some(self.last_child)
    }

    pub(crate) fn prev(&self) -> Option<u32> {
        some(self.prev)
    }

    pub(crate) fn next(&self) -> Option<u32> {
        some(self.next)
    }
}

/// A node that carries [`Links`]: the nodes of a [`Document`], and the inlines of a block
/// while they are parsed.
pub(crate) trait Linked {
    fn links(&self) -> &Links;
    fn links_mut(&mut self) -> &mut Links;
}

/// Nodes in one array, linked to their parent and siblings by index. Nodes are never
/// removed from the array; a detached node stays unused.
#[derive(Clone, Debug)]
pub(crate) struct Tree<T> {
    pub(crate) nodes: Vec<T>,
}

impl<T: Linked> Tree<T> {
    pub(crate) fn new() -> Self {
        Tree { nodes: Vec::new() }
    }

    pub(crate) fn links(&self, id: u32) -> &Links {
        self.nodes[id as usize].links()
    }

    fn links_mut(&mut self, id: u32) -> &mut Links {
        self.nodes[id as usize].links_mut()
    }

    /// Adds a node that is not linked into the tree yet; its links are reset.
    pub(crate) fn push(&mut self, mut node: T) -> u32 {
        let id = u32::try_from(self.nodes.len())
            .ok()
            .filter(|&id| id != NONE)
            .expect("the input is limited to fewer than 2^32 - 1 nodes");
        *node.links_mut() = Links::UNLINKED;
        self.nodes.push(node);
        id
    }

    pub(crate) fn append_child(&mut self, parent: u32, child: u32) {
        let last = self.links(parent).last_child;
        {
            let node = self.links_mut(child);
            node.parent = parent;
            node.prev = last;
            node.next = NONE;
        }
        match some(last) {
            Some(last) => self.links_mut(last).next = child,
            None => self.links_mut(parent).first_child = child,
        }
        self.links_mut(parent).last_child = child;
    }

    /// Links `node` into the tree right after `sibling`.
    pub(crate) fn insert_after(&mut self, sibling: u32, node: u32) {
        let Links { parent, next, .. } = *self.links(sibling);
        {
            let n = self.links_mut(node);
            n.parent = parent;
            n.prev = sibling;
            n.next = next;
        }
        self.links_mut(sibling).next = node;
        match some(next) {
            Some(next) => self.links_mut(next).prev = node,
            None => {
                if let Some(parent) = some(parent) {
                    self.links_mut(parent).last_child = node;
                }
            }
        }
    }

    /// Links `node` into the tree right before `sibling`.
    pub(crate) fn insert_before(&mut self, sibling: u32, node: u32) {
        let Links { parent, prev, .. } = *self.links(sibling);
        {
            let n = self.links_mut(node);
            n.parent = parent;
            n.prev = prev;
            n.next = sibling;
        }
        self.links_mut(sibling).prev = node;
        match some(prev) {
            Some(prev) => self.links_mut(prev).next = node,
            None => {
                if let Some(parent) = some(parent) {
                    self.links_mut(parent).first_child = node;
                }
            }
        }
    }

    /// Unlinks `node` (with its children) from its parent and siblings.
    pub(crate) fn detach(&mut self, node: u32) {
        let Links {
            parent, prev, next, ..
        } = *self.links(node);
        match some(prev) {
            Some(prev) => self.links_mut(prev).next = next,
            None => {
                if let Some(parent) = some(parent) {
                    self.links_mut(parent).first_child = next;
                }
            }
        }
        match some(next) {
            Some(next) => self.links_mut(next).prev = prev,
            None => {
                if let Some(parent) = some(parent) {
                    self.links_mut(parent).last_child = prev;
                }
            }
        }
        let n = self.links_mut(node);
        n.parent = NONE;
        n.prev = NONE;
        n.next = NONE;
    }

    /// Moves the siblings strictly between `after` and `before` (`before` = `None`: to the
    /// end) to the end of `new_parent`'s children. `new_parent` must not be linked between
    /// them.
    pub(crate) fn move_siblings(&mut self, after: u32, before: Option<u32>, new_parent: u32) {
        let before = index_of(before);
        let mut cur = self.links(after).next;
        while cur != before {
            let id = some(cur).expect("`before` follows `after` among the same siblings");
            cur = self.links(id).next;
            self.detach(id);
            self.append_child(new_parent, id);
        }
    }

    /// Replaces `node` by its children, in place.
    pub(crate) fn unwrap_node(&mut self, node: u32) {
        let mut anchor = node;
        while let Some(child) = self.links(node).first_child() {
            self.detach(child);
            self.insert_after(anchor, child);
            anchor = child;
        }
        self.detach(node);
    }
}

/// A node of the document.
#[derive(Clone, Debug)]
pub struct Node {
    pub(crate) kind: NodeKind,
    links: Links,
    pub(crate) line: u32,
    pub(crate) column: u32,
}

impl Linked for Node {
    fn links(&self) -> &Links {
        &self.links
    }

    fn links_mut(&mut self) -> &mut Links {
        &mut self.links
    }
}

impl Node {
    pub fn kind(&self) -> &NodeKind {
        &self.kind
    }

    pub fn parent(&self) -> Option<NodeId> {
        self.links.parent().map(NodeId)
    }

    pub fn first_child(&self) -> Option<NodeId> {
        self.links.first_child().map(NodeId)
    }

    pub fn last_child(&self) -> Option<NodeId> {
        self.links.last_child().map(NodeId)
    }

    pub fn next_sibling(&self) -> Option<NodeId> {
        self.links.next().map(NodeId)
    }

    pub fn prev_sibling(&self) -> Option<NodeId> {
        self.links.prev().map(NodeId)
    }

    /// The line where the node starts, counted from 1. An inline node has the position of
    /// the block that holds it.
    pub fn line(&self) -> u32 {
        self.line
    }

    /// The column where the node starts, counted from 1 in Unicode scalar values (a tab is
    /// one column).
    pub fn column(&self) -> u32 {
        self.column
    }
}

/// A parsed Markdown document.
#[derive(Clone, Debug)]
pub struct Document {
    pub(crate) tree: Tree<Node>,
}

/// The children of a node, in order.
pub struct Children<'a> {
    doc: &'a Document,
    next: Option<NodeId>,
}

impl Iterator for Children<'_> {
    type Item = NodeId;

    fn next(&mut self) -> Option<NodeId> {
        let id = self.next?;
        self.next = self.doc.node(id).next_sibling();
        Some(id)
    }
}

impl Document {
    pub(crate) fn new() -> Self {
        let mut doc = Document { tree: Tree::new() };
        doc.new_node(NodeKind::Document, 1, 1);
        doc
    }

    /// The [`NodeKind::Document`] node.
    pub fn root(&self) -> NodeId {
        NodeId(0)
    }

    pub fn node(&self, id: NodeId) -> &Node {
        &self.tree.nodes[id.index()]
    }

    pub fn children(&self, id: NodeId) -> Children<'_> {
        Children {
            doc: self,
            next: self.node(id).first_child(),
        }
    }

    pub(crate) fn node_mut(&mut self, id: NodeId) -> &mut Node {
        &mut self.tree.nodes[id.index()]
    }

    pub(crate) fn kind(&self, id: NodeId) -> &NodeKind {
        &self.node(id).kind
    }

    pub(crate) fn kind_mut(&mut self, id: NodeId) -> &mut NodeKind {
        &mut self.tree.nodes[id.index()].kind
    }

    /// Adds a node that is not linked into the tree yet.
    pub(crate) fn new_node(&mut self, kind: NodeKind, line: u32, column: u32) -> NodeId {
        NodeId(self.tree.push(Node {
            kind,
            links: Links::UNLINKED,
            line,
            column,
        }))
    }

    pub(crate) fn append_child(&mut self, parent: NodeId, child: NodeId) {
        self.tree.append_child(parent.0, child.0);
    }

    /// Links `node` into the tree right after `sibling`.
    pub(crate) fn insert_after(&mut self, sibling: NodeId, node: NodeId) {
        self.tree.insert_after(sibling.0, node.0);
    }

    /// Links `node` into the tree right before `sibling`.
    pub(crate) fn insert_before(&mut self, sibling: NodeId, node: NodeId) {
        self.tree.insert_before(sibling.0, node.0);
    }

    /// Unlinks `node` (with its children) from its parent and siblings.
    pub(crate) fn detach(&mut self, node: NodeId) {
        self.tree.detach(node.0);
    }

    /// Replaces `node` by its children, in place.
    pub(crate) fn unwrap_node(&mut self, node: NodeId) {
        self.tree.unwrap_node(node.0);
    }
}
