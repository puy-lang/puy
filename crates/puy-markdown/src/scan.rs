//! Scanners shared by the block and inline parsers: character classes, character
//! references, link labels, destinations and titles, and HTML tags.

use crate::tables::{ENTITY_ENDS, ENTITY_TEXT, PUNCTUATION};

/// The longest link label, in characters (CommonMark: "at most 999 characters").
pub(crate) const MAX_LABEL_CHARS: usize = 999;

pub(crate) fn is_ascii_punct(b: u8) -> bool {
    b.is_ascii_punctuation()
}

pub(crate) fn is_space_or_tab(b: u8) -> bool {
    b == b' ' || b == b'\t'
}

/// A Unicode whitespace character: the `Zs` category, tab, line feed, form feed, carriage return.
pub(crate) fn is_unicode_whitespace(c: char) -> bool {
    matches!(
        c,
        '\t' | '\n' | '\u{c}' | '\r' | ' ' | '\u{a0}' | '\u{1680}' | '\u{2000}'
            ..='\u{200a}' | '\u{202f}' | '\u{205f}' | '\u{3000}'
    )
}

/// A Unicode punctuation character: the `P` and `S` general categories.
pub(crate) fn is_unicode_punct(c: char) -> bool {
    let cp = c as u32;
    if cp < 0x80 {
        return c.is_ascii_punctuation();
    }
    PUNCTUATION
        .binary_search_by(|&(first, last)| {
            if last < cp {
                std::cmp::Ordering::Less
            } else if first > cp {
                std::cmp::Ordering::Greater
            } else {
                std::cmp::Ordering::Equal
            }
        })
        .is_ok()
}

/// Reads a character reference at `s[pos]` (`&`): `&name;`, `&#digits;` or `&#xhex;`.
/// Returns the replacement text and the index after the `;`.
pub(crate) fn entity_at(s: &str, pos: usize) -> Option<(EntityText, usize)> {
    let b = s.as_bytes();
    debug_assert_eq!(b[pos], b'&');
    let mut i = pos + 1;
    if b.get(i) == Some(&b'#') {
        i += 1;
        let hex = matches!(b.get(i), Some(b'x' | b'X'));
        if hex {
            i += 1;
        }
        let start = i;
        let max = if hex { 6 } else { 7 };
        while i < b.len()
            && i - start < max
            && (if hex {
                b[i].is_ascii_hexdigit()
            } else {
                b[i].is_ascii_digit()
            })
        {
            i += 1;
        }
        if i == start || b.get(i) != Some(&b';') {
            return None;
        }
        let value = u32::from_str_radix(&s[start..i], if hex { 16 } else { 10 })
            .expect("at most 7 digits fit in u32");
        let c = if value == 0 {
            '\u{fffd}'
        } else {
            char::from_u32(value).unwrap_or('\u{fffd}')
        };
        return Some((EntityText::Char(c), i + 1));
    }
    let start = i;
    // The longest name has 32 characters.
    while i < b.len() && i - start <= 32 && b[i].is_ascii_alphanumeric() {
        i += 1;
    }
    if i == start || b.get(i) != Some(&b';') {
        return None;
    }
    let name = &s[start..i];
    Some((EntityText::Str(named_entity(name)?), i + 1))
}

/// The characters of the named character reference `name` (without the `&` and `;`).
fn named_entity(name: &str) -> Option<&'static str> {
    let (mut lo, mut hi) = (0, ENTITY_ENDS.len());
    while lo < hi {
        let mid = lo + (hi - lo) / 2;
        let (entry, chars) = entity(mid);
        match entry.cmp(name) {
            std::cmp::Ordering::Equal => return Some(chars),
            std::cmp::Ordering::Less => lo = mid + 1,
            std::cmp::Ordering::Greater => hi = mid,
        }
    }
    None
}

/// The name and the characters of the `i`-th named character reference of the tables.
fn entity(i: usize) -> (&'static str, &'static str) {
    let start = match i {
        0 => 0,
        _ => usize::from(ENTITY_ENDS[i - 1].1),
    };
    let (name_end, end) = ENTITY_ENDS[i];
    let name_end = usize::from(name_end);
    (
        &ENTITY_TEXT[start..name_end],
        &ENTITY_TEXT[name_end..usize::from(end)],
    )
}

pub(crate) enum EntityText {
    Char(char),
    Str(&'static str),
}

impl EntityText {
    pub(crate) fn push_to(&self, out: &mut String) {
        match self {
            EntityText::Char(c) => out.push(*c),
            EntityText::Str(s) => out.push_str(s),
        }
    }
}

/// Replaces backslash escapes and character references (destinations, titles, info strings).
pub(crate) fn unescape(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    let mut plain = 0;
    while i < b.len() {
        match b[i] {
            b'\\' if i + 1 < b.len() && is_ascii_punct(b[i + 1]) => {
                out.push_str(&s[plain..i]);
                out.push(b[i + 1] as char);
                i += 2;
                plain = i;
            }
            b'&' => {
                if let Some((text, end)) = entity_at(s, i) {
                    out.push_str(&s[plain..i]);
                    text.push_to(&mut out);
                    i = end;
                    plain = i;
                } else {
                    i += 1;
                }
            }
            _ => i += 1,
        }
    }
    out.push_str(&s[plain..]);
    out
}

/// Scans a link label starting at `s[pos]` (`[`). Returns the index after the closing `]`.
/// The label has at most 999 characters and no unescaped brackets; whether it has a
/// non-whitespace character is left to the caller ([`normalize_label`] is empty otherwise).
pub(crate) fn scan_link_label(s: &str, pos: usize) -> Option<usize> {
    let b = s.as_bytes();
    debug_assert_eq!(b[pos], b'[');
    let mut i = pos + 1;
    let mut chars = 0;
    while i < b.len() {
        match b[i] {
            b']' => return Some(i + 1),
            b'[' => return None,
            b'\\' if i + 1 < b.len() && is_ascii_punct(b[i + 1]) => {
                i += 2;
                chars += 2;
            }
            c => {
                i += 1;
                // Count characters, not bytes: continuation bytes do not start one.
                if c & 0xC0 != 0x80 {
                    chars += 1;
                }
            }
        }
        if chars > MAX_LABEL_CHARS {
            return None;
        }
    }
    None
}

/// Whether `text` (the inside of brackets) is a valid link label: at most 999 characters
/// and no unescaped brackets.
pub(crate) fn is_valid_label_text(text: &str) -> bool {
    // Every character takes at most 4 bytes; longer text cannot fit.
    if text.len() > MAX_LABEL_CHARS * 4 {
        return false;
    }
    let b = text.as_bytes();
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'[' | b']' => return false,
            b'\\' if i + 1 < b.len() && is_ascii_punct(b[i + 1]) => i += 2,
            _ => i += 1,
        }
    }
    text.chars().count() <= MAX_LABEL_CHARS
}

/// Normalizes a link label for matching: Unicode case fold, whitespace collapsed to one
/// space, trimmed. An empty result means the label has no non-whitespace character.
pub(crate) fn normalize_label(label: &str) -> String {
    let mut out = String::with_capacity(label.len());
    for word in label
        .split([' ', '\t', '\n', '\r'])
        .filter(|w| !w.is_empty())
    {
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(word);
    }
    // Lowercasing and then uppercasing folds `ẞ` and `SS` (and `ς` and `σ`) together.
    out.to_lowercase().to_uppercase()
}

/// A link destination: the raw text (before unescaping) and the index after it.
pub(crate) struct Destination<'a> {
    pub(crate) raw: &'a str,
    pub(crate) end: usize,
}

/// Scans a link destination in pointy brackets at `s[pos]` (`<`).
pub(crate) fn scan_pointy_destination(s: &str, pos: usize) -> Option<Destination<'_>> {
    let b = s.as_bytes();
    let mut i = pos + 1;
    while i < b.len() {
        match b[i] {
            b'>' => {
                return Some(Destination {
                    raw: &s[pos + 1..i],
                    end: i + 1,
                });
            }
            b'<' | b'\n' => return None,
            b'\\' if i + 1 < b.len() && is_ascii_punct(b[i + 1]) => i += 2,
            _ => i += 1,
        }
    }
    None
}

/// Scans a link destination without pointy brackets at `s[pos]` by walking it: no spaces
/// or ASCII control characters, parentheses balanced unless escaped. Used for the
/// definitions, which are read once each; inline links use [`InlineScanner`].
pub(crate) fn scan_plain_destination(s: &str, pos: usize) -> Option<Destination<'_>> {
    let b = s.as_bytes();
    let mut i = pos;
    let mut depth = 0usize;
    while i < b.len() {
        match b[i] {
            b'\\' if i + 1 < b.len() && is_ascii_punct(b[i + 1]) => {
                i += 2;
                continue;
            }
            b'(' => depth += 1,
            b')' => {
                if depth == 0 {
                    break;
                }
                depth -= 1;
            }
            c if c <= b' ' || c == 0x7f => break,
            _ => {}
        }
        i += 1;
    }
    if i == pos || depth != 0 {
        return None;
    }
    Some(Destination {
        raw: &s[pos..i],
        end: i,
    })
}

/// Scans a link title at `s[pos]` (`"`, `'` or `(`). Returns the raw text inside and the
/// index after the closing delimiter.
pub(crate) fn scan_title(s: &str, pos: usize) -> Option<(&str, usize)> {
    let b = s.as_bytes();
    let close = match b.get(pos)? {
        b'"' => b'"',
        b'\'' => b'\'',
        b'(' => b')',
        _ => return None,
    };
    let mut i = pos + 1;
    while i < b.len() {
        match b[i] {
            c if c == close => return Some((&s[pos + 1..i], i + 1)),
            b'(' if close == b')' => return None,
            b'\\' if i + 1 < b.len() && is_ascii_punct(b[i + 1]) => i += 2,
            _ => i += 1,
        }
    }
    None
}

/// Skips spaces and tabs, then at most one line ending and the spaces and tabs after it.
pub(crate) fn skip_ws_one_newline(s: &str, mut i: usize) -> usize {
    let b = s.as_bytes();
    while i < b.len() && is_space_or_tab(b[i]) {
        i += 1;
    }
    if i < b.len() && b[i] == b'\n' {
        i += 1;
        while i < b.len() && is_space_or_tab(b[i]) {
            i += 1;
        }
    }
    i
}

/// Percent-encodes the characters of a URL that may not appear in one, keeping existing
/// `%XX` escapes.
pub(crate) fn normalize_url(url: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let b = url.as_bytes();
    let mut out = String::with_capacity(url.len());
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        let keep = c.is_ascii_alphanumeric()
            || matches!(
                c,
                b'-' | b'.'
                    | b'_'
                    | b'~'
                    | b'!'
                    | b'$'
                    | b'&'
                    | b'\''
                    | b'('
                    | b')'
                    | b'*'
                    | b'+'
                    | b','
                    | b';'
                    | b'='
                    | b':'
                    | b'/'
                    | b'?'
                    | b'#'
                    | b'@'
            );
        if keep {
            out.push(c as char);
        } else if c == b'%'
            && b.get(i + 1).is_some_and(u8::is_ascii_hexdigit)
            && b.get(i + 2).is_some_and(u8::is_ascii_hexdigit)
        {
            out.push('%');
        } else {
            out.push('%');
            out.push(HEX[(c >> 4) as usize] as char);
            out.push(HEX[(c & 0xF) as usize] as char);
        }
        i += 1;
    }
    out
}

/// Whether a URL starts with a scheme that runs code or reads local files
/// (`javascript:`, `vbscript:`, `file:`, and `data:` except some image types).
pub(crate) fn is_unsafe_url(url: &str) -> bool {
    let lower: String = url.chars().take(16).flat_map(char::to_lowercase).collect();
    if lower.starts_with("javascript:")
        || lower.starts_with("vbscript:")
        || lower.starts_with("file:")
    {
        return true;
    }
    if lower.starts_with("data:") {
        return ![
            "data:image/png",
            "data:image/gif",
            "data:image/jpeg",
            "data:image/webp",
        ]
        .iter()
        .any(|safe| lower.starts_with(safe));
    }
    false
}

/// The kind of HTML construct that starts at a `<` (CommonMark's "HTML tag").
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum TagKind {
    Open,
    Closing,
    Other,
}

/// Finds `pat` in `s` at or after `from`, remembering the answer so that repeated searches
/// from increasing positions take linear time in total.
#[derive(Default)]
pub(crate) struct FindCache {
    from: usize,
    found: Option<Option<usize>>,
}

impl FindCache {
    pub(crate) fn find(&mut self, s: &str, pat: &str, from: usize) -> Option<usize> {
        if let Some(found) = self.found
            && from >= self.from
        {
            match found {
                None => return None,
                Some(at) if at >= from => return Some(at),
                Some(_) => {}
            }
        }
        let found = s
            .get(from..)
            .and_then(|rest| rest.find(pat))
            .map(|at| at + from);
        self.from = from;
        self.found = Some(found);
        found
    }
}

/// The caches of the searches for the ends of comments, processing instructions,
/// declarations and CDATA sections.
#[derive(Default)]
pub(crate) struct HtmlCaches {
    comment: FindCache,
    pi: FindCache,
    decl: FindCache,
    cdata: FindCache,
}

fn scan_tag_name(b: &[u8], mut i: usize) -> Option<usize> {
    if !b.get(i).is_some_and(u8::is_ascii_alphabetic) {
        return None;
    }
    i += 1;
    while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'-') {
        i += 1;
    }
    Some(i)
}

/// Skips spaces, tabs and at most one line ending. Returns the new index and whether
/// anything was skipped.
fn skip_tag_ws(b: &[u8], mut i: usize) -> (usize, bool) {
    let start = i;
    let mut newline = false;
    while i < b.len() {
        match b[i] {
            b' ' | b'\t' => i += 1,
            b'\n' if !newline => {
                newline = true;
                i += 1;
            }
            _ => break,
        }
    }
    (i, i > start)
}

/// Scans an open tag at `s[pos]` (`<`). Returns the index after `>`.
pub(crate) fn scan_open_tag(s: &str, pos: usize) -> Option<usize> {
    let b = s.as_bytes();
    let mut i = scan_tag_name(b, pos + 1)?;
    loop {
        let (j, had_ws) = skip_tag_ws(b, i);
        i = j;
        match b.get(i)? {
            b'>' => return Some(i + 1),
            b'/' => return (b.get(i + 1) == Some(&b'>')).then_some(i + 2),
            &c if had_ws && (c.is_ascii_alphabetic() || c == b'_' || c == b':') => {
                // An attribute name, then an optional value specification.
                i += 1;
                while i < b.len()
                    && (b[i].is_ascii_alphanumeric() || matches!(b[i], b'_' | b'.' | b':' | b'-'))
                {
                    i += 1;
                }
                let (j, _) = skip_tag_ws(b, i);
                if b.get(j) == Some(&b'=') {
                    let (k, _) = skip_tag_ws(b, j + 1);
                    i = scan_attribute_value(b, k)?;
                }
            }
            _ => return None,
        }
    }
}

fn scan_attribute_value(b: &[u8], i: usize) -> Option<usize> {
    match *b.get(i)? {
        q @ (b'"' | b'\'') => {
            let end = b[i + 1..].iter().position(|&c| c == q)?;
            Some(i + 1 + end + 1)
        }
        _ => {
            let mut j = i;
            while j < b.len()
                && !matches!(
                    b[j],
                    b' ' | b'\t' | b'\n' | b'"' | b'\'' | b'=' | b'<' | b'>' | b'`'
                )
            {
                j += 1;
            }
            (j > i).then_some(j)
        }
    }
}

/// Scans a closing tag at `s[pos]` (`<`). Returns the index after `>`.
pub(crate) fn scan_closing_tag(s: &str, pos: usize) -> Option<usize> {
    let b = s.as_bytes();
    if b.get(pos + 1) != Some(&b'/') {
        return None;
    }
    let i = scan_tag_name(b, pos + 2)?;
    let (i, _) = skip_tag_ws(b, i);
    (b.get(i) == Some(&b'>')).then_some(i + 1)
}

/// Scans an HTML tag (open or closing tag, comment, processing instruction, declaration,
/// CDATA section) at `s[pos]` (`<`). Returns its kind and the index after it.
pub(crate) fn scan_html_tag(
    s: &str,
    pos: usize,
    caches: &mut HtmlCaches,
) -> Option<(TagKind, usize)> {
    let b = s.as_bytes();
    match b.get(pos + 1)? {
        b'/' => scan_closing_tag(s, pos).map(|end| (TagKind::Closing, end)),
        b'?' => {
            let at = caches.pi.find(s, "?>", pos + 2)?;
            Some((TagKind::Other, at + 2))
        }
        b'!' => {
            let rest = &s[pos..];
            if rest.starts_with("<!-->") {
                return Some((TagKind::Other, pos + 5));
            }
            if rest.starts_with("<!--->") {
                return Some((TagKind::Other, pos + 6));
            }
            if rest.starts_with("<!--") {
                let at = caches.comment.find(s, "-->", pos + 4)?;
                return Some((TagKind::Other, at + 3));
            }
            if rest.starts_with("<![CDATA[") {
                let at = caches.cdata.find(s, "]]>", pos + 9)?;
                return Some((TagKind::Other, at + 3));
            }
            if b.get(pos + 2).is_some_and(u8::is_ascii_alphabetic) {
                let at = caches.decl.find(s, ">", pos + 3)?;
                return Some((TagKind::Other, at + 1));
            }
            None
        }
        _ => scan_open_tag(s, pos).map(|end| (TagKind::Open, end)),
    }
}

/// Scans an autolink at `s[pos]` (`<`). Returns the URL to link to (with `mailto:` for an
/// email address), the text to show and the index after `>`.
pub(crate) fn scan_autolink(s: &str, pos: usize) -> Option<(String, &str, usize)> {
    let b = s.as_bytes();
    let start = pos + 1;
    // An absolute URI: a scheme of 2 to 32 characters, `:`, then no spaces, `<`, `>` or controls.
    let mut i = start;
    if b.get(i).is_some_and(u8::is_ascii_alphabetic) {
        i += 1;
        while i < b.len()
            && i - start < 33
            && (b[i].is_ascii_alphanumeric() || matches!(b[i], b'+' | b'.' | b'-'))
        {
            i += 1;
        }
        if (2..=32).contains(&(i - start)) && b.get(i) == Some(&b':') {
            i += 1;
            while i < b.len() && !matches!(b[i], b'<' | b'>') && b[i] > b' ' && b[i] != 0x7f {
                i += 1;
            }
            if b.get(i) == Some(&b'>') {
                let text = &s[start..i];
                return Some((text.to_string(), text, i + 1));
            }
            return None;
        }
    }
    // An email address.
    let mut i = start;
    while i < b.len() && is_email_local_byte(b[i]) {
        i += 1;
    }
    if i == start || b.get(i) != Some(&b'@') {
        return None;
    }
    i += 1;
    loop {
        // A label: alphanumeric at both ends, hyphens inside, at most 63 characters.
        let label = i;
        while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'-') && i - label < 63 {
            i += 1;
        }
        if i == label || !b[label].is_ascii_alphanumeric() || !b[i - 1].is_ascii_alphanumeric() {
            return None;
        }
        match b.get(i) {
            Some(b'.') => i += 1,
            Some(b'>') => {
                let text = &s[start..i];
                return Some((format!("mailto:{text}"), text, i + 1));
            }
            _ => return None,
        }
    }
}

/// Whether `b` may be in the part of an email autolink before `@`. A `match` rather than a
/// search of a list of the punctuation, which costs a call of `memchr` a byte.
fn is_email_local_byte(b: u8) -> bool {
    match b {
        b'0'..=b'9' | b'A'..=b'Z' | b'a'..=b'z' => true,
        // The punctuation `.!#$%&'*+/=?^_{|}~-` and the backtick.
        b'.' | b'!' | b'#'..=b'\'' | b'*' | b'+' | b'/' | b'=' | b'?' | b'-' => true,
        b'^'..=b'`' | b'{'..=b'~' => true,
        _ => false,
    }
}
