//! Rendering to HTML in the form of the CommonMark examples (`<br />`, `<hr />`, a line
//! ending after each block).

use crate::Options;
use crate::gfm::push_filtered_html;
use crate::scan::{is_unsafe_url, normalize_url};
use crate::tree::{Alignment, Document, ListKind, NodeId, NodeKind};

pub(crate) fn escape_into(out: &mut String, text: &str) {
    let mut plain = 0;
    for (i, b) in text.bytes().enumerate() {
        let entity = match b {
            b'&' => "&amp;",
            b'<' => "&lt;",
            b'>' => "&gt;",
            b'"' => "&quot;",
            _ => continue,
        };
        out.push_str(&text[plain..i]);
        out.push_str(entity);
        plain = i + 1;
    }
    out.push_str(&text[plain..]);
}

/// Starts a new line unless the output is empty or already at the start of one.
fn cr(out: &mut String) {
    if !out.is_empty() && !out.ends_with('\n') {
        out.push('\n');
    }
}

/// Writes raw HTML that is allowed through: unchanged, or with the GFM tag filter.
fn push_raw_html(out: &mut String, html: &str, options: &Options) {
    if options.gfm {
        push_filtered_html(out, html);
    } else {
        out.push_str(html);
    }
}

fn push_url(out: &mut String, url: &str, options: &Options) {
    if options.allow_unsafe_urls || !is_unsafe_url(url) {
        escape_into(out, &normalize_url(url));
    }
}

impl Document {
    /// Renders the document to HTML.
    pub fn to_html(&self, options: &Options) -> String {
        let mut out = String::new();
        let mut stack = vec![(self.root(), true)];
        while let Some((id, entering)) = stack.pop() {
            if entering {
                let descend = self.enter(id, &mut out, options);
                if descend {
                    stack.push((id, false));
                    // Push the children in reverse so that the first is visited first.
                    let mut child = self.node(id).last_child();
                    while let Some(c) = child {
                        stack.push((c, true));
                        child = self.node(c).prev_sibling();
                    }
                } else {
                    self.exit(id, &mut out);
                }
            } else {
                self.exit(id, &mut out);
            }
        }
        out
    }

    fn in_tight_list(&self, paragraph: NodeId) -> bool {
        let Some(item) = self.node(paragraph).parent() else {
            return false;
        };
        if !matches!(self.kind(item), NodeKind::Item) {
            return false;
        }
        let list = self.node(item).parent().expect("an item is in a list");
        matches!(self.kind(list), NodeKind::List { tight: true, .. })
    }

    /// Writes the opening of a node. Returns whether to visit its children.
    fn enter(&self, id: NodeId, out: &mut String, options: &Options) -> bool {
        match self.kind(id) {
            NodeKind::Document => {}
            NodeKind::BlockQuote => {
                cr(out);
                out.push_str("<blockquote>\n");
            }
            NodeKind::List { kind, .. } => {
                cr(out);
                match kind {
                    ListKind::Bullet(_) => out.push_str("<ul>\n"),
                    ListKind::Ordered { start: 1, .. } => out.push_str("<ol>\n"),
                    ListKind::Ordered { start, .. } => {
                        out.push_str(&format!("<ol start=\"{start}\">\n"))
                    }
                }
            }
            NodeKind::Item => {
                cr(out);
                out.push_str("<li>");
            }
            NodeKind::Paragraph => {
                if !self.in_tight_list(id) {
                    cr(out);
                    out.push_str("<p>");
                }
            }
            NodeKind::Heading { level, .. } => {
                cr(out);
                out.push_str(&format!("<h{level}>"));
            }
            NodeKind::ThematicBreak => {
                cr(out);
                out.push_str("<hr />\n");
            }
            NodeKind::CodeBlock { info, literal, .. } => {
                cr(out);
                out.push_str("<pre><code");
                let language = info.split([' ', '\t']).next().unwrap_or("");
                if !language.is_empty() {
                    out.push_str(" class=\"language-");
                    escape_into(out, language);
                    out.push('"');
                }
                out.push('>');
                escape_into(out, literal);
                out.push_str("</code></pre>\n");
            }
            NodeKind::HtmlBlock { literal } => {
                cr(out);
                if options.allow_raw_html {
                    push_raw_html(out, literal, options);
                } else {
                    out.push_str("<p>");
                    escape_into(out, literal.trim_end_matches('\n'));
                    out.push_str("</p>\n");
                }
            }
            NodeKind::Table { .. } => {
                cr(out);
                out.push_str("<table>\n");
            }
            NodeKind::TableRow { header: true } => out.push_str("<thead>\n<tr>\n"),
            NodeKind::TableRow { header: false } => {
                if self.node(id).prev_sibling().is_some_and(|prev| {
                    matches!(self.kind(prev), NodeKind::TableRow { header: true })
                }) {
                    out.push_str("<tbody>\n");
                }
                out.push_str("<tr>\n");
            }
            NodeKind::TableCell { header, alignment } => {
                out.push_str(if *header { "<th" } else { "<td" });
                match alignment {
                    Alignment::None => {}
                    Alignment::Left => out.push_str(" align=\"left\""),
                    Alignment::Center => out.push_str(" align=\"center\""),
                    Alignment::Right => out.push_str(" align=\"right\""),
                }
                out.push('>');
            }
            NodeKind::TaskCheckbox { checked } => out.push_str(if *checked {
                "<input type=\"checkbox\" checked=\"\" disabled=\"\" />"
            } else {
                "<input type=\"checkbox\" disabled=\"\" />"
            }),
            NodeKind::Text(text) => escape_into(out, text),
            NodeKind::SoftBreak => out.push_str(if options.hard_breaks {
                "<br />\n"
            } else {
                "\n"
            }),
            NodeKind::HardBreak => out.push_str("<br />\n"),
            NodeKind::Code(code) => {
                out.push_str("<code>");
                escape_into(out, code);
                out.push_str("</code>");
            }
            NodeKind::HtmlInline(html) => {
                if options.allow_raw_html {
                    push_raw_html(out, html, options);
                } else {
                    escape_into(out, html);
                }
            }
            NodeKind::Emph(_) => out.push_str("<em>"),
            NodeKind::Strong(_) => out.push_str("<strong>"),
            NodeKind::Strikethrough(_) => out.push_str("<del>"),
            NodeKind::Link { url, title } => {
                out.push_str("<a href=\"");
                push_url(out, url, options);
                out.push('"');
                if !title.is_empty() {
                    out.push_str(" title=\"");
                    escape_into(out, title);
                    out.push('"');
                }
                out.push('>');
            }
            NodeKind::Image { url, title } => {
                out.push_str("<img src=\"");
                push_url(out, url, options);
                out.push_str("\" alt=\"");
                self.plain_text(id, out);
                out.push('"');
                if !title.is_empty() {
                    out.push_str(" title=\"");
                    escape_into(out, title);
                    out.push('"');
                }
                out.push_str(" />");
                return false;
            }
        }
        self.node(id).first_child().is_some()
            || matches!(
                self.kind(id),
                NodeKind::BlockQuote
                    | NodeKind::List { .. }
                    | NodeKind::Item
                    | NodeKind::Paragraph
                    | NodeKind::Heading { .. }
                    | NodeKind::Emph(_)
                    | NodeKind::Strong(_)
                    | NodeKind::Strikethrough(_)
                    | NodeKind::Link { .. }
                    | NodeKind::Table { .. }
                    | NodeKind::TableRow { .. }
                    | NodeKind::TableCell { .. }
            )
    }

    fn exit(&self, id: NodeId, out: &mut String) {
        match self.kind(id) {
            NodeKind::BlockQuote => {
                cr(out);
                out.push_str("</blockquote>\n");
            }
            NodeKind::List { kind, .. } => {
                cr(out);
                out.push_str(if matches!(kind, ListKind::Bullet(_)) {
                    "</ul>\n"
                } else {
                    "</ol>\n"
                });
            }
            NodeKind::Item => out.push_str("</li>\n"),
            NodeKind::Paragraph => {
                if !self.in_tight_list(id) {
                    out.push_str("</p>\n");
                }
            }
            NodeKind::Heading { level, .. } => out.push_str(&format!("</h{level}>\n")),
            NodeKind::Emph(_) => out.push_str("</em>"),
            NodeKind::Strong(_) => out.push_str("</strong>"),
            NodeKind::Strikethrough(_) => out.push_str("</del>"),
            NodeKind::Link { .. } => out.push_str("</a>"),
            NodeKind::Table { .. } => {
                if self.node(id).last_child().is_some_and(|last| {
                    matches!(self.kind(last), NodeKind::TableRow { header: false })
                }) {
                    out.push_str("</tbody>\n");
                }
                out.push_str("</table>\n");
            }
            NodeKind::TableRow { header } => out.push_str(if *header {
                "</tr>\n</thead>\n"
            } else {
                "</tr>\n"
            }),
            NodeKind::TableCell { header, .. } => {
                out.push_str(if *header { "</th>\n" } else { "</td>\n" })
            }
            _ => {}
        }
    }

    /// The text of the inlines under `id` without markup (the `alt` of an image).
    fn plain_text(&self, id: NodeId, out: &mut String) {
        let mut stack = Vec::new();
        let mut child = self.node(id).last_child();
        while let Some(c) = child {
            stack.push(c);
            child = self.node(c).prev_sibling();
        }
        while let Some(c) = stack.pop() {
            match self.kind(c) {
                NodeKind::Text(text) | NodeKind::Code(text) | NodeKind::HtmlInline(text) => {
                    escape_into(out, text)
                }
                NodeKind::SoftBreak | NodeKind::HardBreak => out.push('\n'),
                _ => {
                    let mut child = self.node(c).last_child();
                    while let Some(gc) = child {
                        stack.push(gc);
                        child = self.node(gc).prev_sibling();
                    }
                }
            }
        }
    }
}
