#![forbid(unsafe_code)]
#![doc = include_str!("../README.md")]

mod parse;
mod resolve;

#[cfg(test)]
mod tests;

use std::fmt;
use std::rc::Rc;

/// The deepest nesting of sequences and mappings, the outermost one included.
pub const MAX_DEPTH: usize = 512;

/// The most nodes of an input, all its documents together, each alias counted as a copy of the
/// node it refers to.
pub const MAX_NODES: usize = 1_000_000;

/// Which plain scalars are booleans.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Version {
    /// `true` and `false` (the core schema of YAML 1.2)
    #[default]
    V1_2,
    /// `yes`, `no`, `on` and `off` too, as YAML 1.1 reads them
    V1_1,
}

/// Parses every document of `source`. A byte order mark at the start is skipped.
pub fn parse_all(source: &str, version: Version) -> Result<Vec<Rc<Node>>, Error> {
    parse::parse(source, version, false)
}

/// Parses `source` as one document: an input without a document is a null, a second document an
/// error.
pub fn parse(source: &str, version: Version) -> Result<Rc<Node>, Error> {
    let mut documents = parse::parse(source, version, true)?;
    Ok(documents
        .pop()
        .unwrap_or_else(|| Rc::new(Node::null(source.len()))))
}

/// A value, with the byte offset in the source where it starts. An alias is the same `Rc` as the
/// node it refers to.
#[derive(Debug)]
pub struct Node {
    pub value: Value,
    pub offset: usize,
    /// A scalar as it was written (without its quotes and escapes): what it is as a key
    text: Rc<str>,
    flow: bool,
    /// The nodes of the tree under this one, itself included, aliases counted as copies
    size: usize,
    /// The levels of sequences and mappings under this one, itself included
    height: usize,
}

impl Node {
    fn null(offset: usize) -> Node {
        Node {
            value: Value::Null,
            offset,
            text: "".into(),
            flow: false,
            size: 1,
            height: 0,
        }
    }

    /// Whether a sequence or a mapping was written in brackets or braces.
    pub fn is_flow(&self) -> bool {
        self.flow
    }
}

#[derive(Clone, Debug)]
pub enum Value {
    Null,
    Boolean(bool),
    Integer(i64),
    Float(f64),
    String(Rc<str>),
    Sequence(Vec<Rc<Node>>),
    /// The keys are distinct, in the order of the source
    Mapping(Vec<(Rc<str>, Rc<Node>)>),
}

/// Why the input is not YAML this crate reads, and where.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Error {
    pub message: String,
    /// The byte offset in the source
    pub offset: usize,
    /// From 1
    pub line: usize,
    /// In Unicode scalar values from the start of the line, from 1
    pub column: usize,
    /// The byte offset of the start of the line
    pub line_start: usize,
}

impl Error {
    fn new(source: &str, message: String, offset: usize) -> Error {
        let bytes = source.as_bytes();
        let (mut line, mut line_start) = (1, 0);
        for (i, &b) in bytes[..offset].iter().enumerate() {
            // A CR is a line break unless an LF follows, which is then the break
            if b == b'\n' || (b == b'\r' && bytes.get(i + 1) != Some(&b'\n')) {
                line += 1;
                line_start = i + 1;
            }
        }
        Error {
            message,
            offset,
            line,
            column: source[line_start..offset].chars().count() + 1,
            line_start,
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} at line {}, column {}",
            self.message, self.line, self.column
        )
    }
}

impl std::error::Error for Error {}
