#![forbid(unsafe_code)]
#![doc = include_str!("../README.md")]

mod block;
mod gfm;
mod html;
mod inline;
mod scan;
mod tables;
mod tree;

#[cfg(test)]
mod tests;

pub use tree::{Alignment, Children, Document, ListKind, Node, NodeId, NodeKind};

/// The nesting depth used when [`Options::max_nesting`] is 0.
pub const DEFAULT_MAX_NESTING: usize = 64;

/// How the input is read and the HTML written.
///
/// Build it from [`Options::default`] and change the fields you need
/// (`Options { allow_raw_html: true, ..Options::default() }`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Options {
    /// Pass raw HTML (blocks and inline tags) through unchanged. When false (the default),
    /// raw HTML is written as escaped text: an HTML block becomes a paragraph of its text.
    /// Raw HTML is never sanitized, so enable this only for trusted input.
    pub allow_raw_html: bool,
    /// Keep link and image URLs that start with `javascript:`, `vbscript:`, `file:` or `data:`
    /// (except `data:image/png`, `gif`, `jpeg` and `webp`). When false (the default), the
    /// `href` or `src` of such a link or image is empty.
    pub allow_unsafe_urls: bool,
    /// Read the GFM 0.29-gfm extensions (the default): tables, strikethrough, task list
    /// items, extended autolinks and, when raw HTML is allowed, the tag filter. When false,
    /// the input is read as plain CommonMark 0.31.2.
    pub gfm: bool,
    /// Write every line ending inside a paragraph as `<br />` (a soft break otherwise).
    pub hard_breaks: bool,
    /// The deepest nesting of block quotes and list items, and separately of emphasis, links
    /// and images. Markers beyond it are read as text. 0 means [`DEFAULT_MAX_NESTING`].
    pub max_nesting: usize,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            allow_raw_html: false,
            allow_unsafe_urls: false,
            gfm: true,
            hard_breaks: false,
            max_nesting: DEFAULT_MAX_NESTING,
        }
    }
}

impl Options {
    pub(crate) fn nesting_limit(&self) -> usize {
        if self.max_nesting == 0 {
            DEFAULT_MAX_NESTING
        } else {
            self.max_nesting
        }
    }
}

/// Parses `source` as CommonMark (with the GFM extensions if [`Options::gfm`]).
pub fn parse(source: &str, options: &Options) -> Document {
    let blocks = block::parse_blocks(source, options);
    inline::parse_inlines(blocks, source.len(), options)
}

/// Parses `source` as CommonMark (with the GFM extensions if [`Options::gfm`]) and renders
/// it to HTML.
pub fn to_html(source: &str, options: &Options) -> String {
    parse(source, options).to_html(options)
}
