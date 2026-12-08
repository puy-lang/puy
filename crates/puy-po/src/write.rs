use std::fmt::Write;

use crate::{Catalog, Comment, Entry, MAX_INPUT_BYTES, parse::ESCAPES};

pub(super) fn catalog(catalog: &Catalog) -> String {
    let mut out = render(catalog, false);
    if out.len() > MAX_INPUT_BYTES {
        // Use only required separators when normalizing a catalog near the input limit.
        out = render(catalog, true);
        // The compact rendering can only add the final newline to the parsed byte count.
        debug_assert!(out.len() <= MAX_INPUT_BYTES + 1);
        if out.len() > MAX_INPUT_BYTES {
            out.pop();
        }
    }
    out
}

fn render(catalog: &Catalog, compact: bool) -> String {
    let mut out = String::new();
    for entry in catalog.entries() {
        if !compact && !out.is_empty() {
            out.push('\n');
        }
        comments(&mut out, &entry.comments, compact);
        fields(&mut out, entry, compact);
    }
    for entry in catalog.obsolete() {
        if !compact && !out.is_empty() {
            out.push('\n');
        }
        // The previous message of an obsolete entry is written `#~|` after its other comments
        let (previous, others): (Vec<Comment>, Vec<Comment>) = entry
            .comments
            .iter()
            .cloned()
            .partition(|comment| matches!(comment, Comment::Previous(_)));
        comments(&mut out, &others, compact);
        for comment in previous {
            if let Comment::Previous(text) = comment {
                out.push_str("#~|");
                if !text.is_empty() {
                    out.push(' ');
                    out.push_str(&text);
                }
                out.push('\n');
            }
        }
        let marker = if compact { "#~" } else { "#~ " };
        let mut body = String::new();
        fields(&mut body, entry, compact);
        for line in body.lines() {
            out.push_str(marker);
            out.push_str(line);
            out.push('\n');
        }
    }
    if !catalog.trailing_comments().is_empty() {
        if !compact && !out.is_empty() {
            out.push('\n');
        }
        comments(&mut out, catalog.trailing_comments(), compact);
    }
    out
}

fn fields(out: &mut String, entry: &Entry, compact: bool) {
    if let Some(context) = &entry.context {
        field(out, "msgctxt", context, compact);
    }
    field(out, "msgid", &entry.msgid, compact);
    if let Some(plural) = &entry.msgid_plural {
        field(out, "msgid_plural", plural, compact);
        for (index, form) in entry.translations.iter().enumerate() {
            if let Some(form) = form {
                write!(out, "msgstr[{index}]").expect("writing to String is infallible");
                quoted(out, form, compact);
            }
        }
    } else if let Some(Some(translation)) = entry.translations.first() {
        field(out, "msgstr", translation, compact);
    }
}

fn comments(out: &mut String, comments: &[Comment], compact: bool) {
    for comment in comments {
        let (marker, text): (_, &str) = match comment {
            Comment::Translator(text) => ("#", text),
            Comment::Extracted(text) => ("#.", text),
            Comment::Reference(text) => ("#:", text),
            Comment::Flags(flags) => ("#,", &flags.join(if compact { "," } else { ", " })),
            Comment::Previous(text) => ("#|", text),
        };
        out.push_str(marker);
        if !text.is_empty() {
            let starts_with_marker = marker == "#" && text.starts_with(['.', ':', ',', '|', '~']);
            if !compact || starts_with_marker || text.starts_with(' ') {
                out.push(' ');
            }
            out.push_str(text);
        }
        out.push('\n');
    }
}

fn field(out: &mut String, name: &str, text: &str, compact: bool) {
    out.push_str(name);
    quoted(out, text, compact);
}

fn quoted(out: &mut String, text: &str, compact: bool) {
    if !compact {
        out.push(' ');
    }
    out.push('"');
    for ch in text.chars() {
        if compact && matches!(ch, '\t' | '\r') {
            out.push(ch);
        } else if let Some((code, _)) = ESCAPES.iter().find(|(_, decoded)| *decoded == ch) {
            out.push('\\');
            out.push(*code);
        } else {
            out.push(ch);
        }
    }
    out.push_str("\"\n");
}

pub(super) fn quote(text: &str) -> String {
    let mut out = String::new();
    quoted(&mut out, text, false);
    // Without the leading space and the newline the field writer adds
    out.trim_start_matches(' ')
        .trim_end_matches('\n')
        .to_string()
}
