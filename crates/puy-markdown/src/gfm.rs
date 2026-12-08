//! Scanners of the GFM 0.29-gfm extensions: table rows, task list markers, extended
//! autolinks and the tag filter.

use crate::scan::is_unicode_whitespace;
use crate::tree::Alignment;

/// Splits a table row at its unescaped pipes. A leading and a trailing pipe do not start or
/// end a cell. Each cell is trimmed, and `\|` in it becomes `|` (also inside code spans, so
/// that a pipe can be written there).
pub(crate) fn split_row(line: &str) -> Vec<String> {
    let b = line.as_bytes();
    let mut cells = Vec::new();
    let mut cell = String::new();
    let mut i = 0;
    // Spaces and tabs before a leading pipe.
    while i < b.len() && (b[i] == b' ' || b[i] == b'\t') {
        i += 1;
    }
    if b.get(i) == Some(&b'|') {
        i += 1;
    } else {
        i = 0;
    }
    let mut plain = i;
    let mut separated = false;
    while i < b.len() {
        match b[i] {
            b'\\' if b.get(i + 1) == Some(&b'|') => {
                cell.push_str(&line[plain..i]);
                cell.push('|');
                i += 2;
                plain = i;
            }
            b'\\' => i += 2,
            b'|' => {
                cell.push_str(&line[plain..i]);
                cells.push(trim_cell(&cell));
                cell.clear();
                i += 1;
                plain = i;
                separated = true;
            }
            _ => i += 1,
        }
    }
    let i = i.min(b.len());
    cell.push_str(&line[plain.min(i)..i]);
    // A trailing pipe (with only spaces after it) does not start another cell.
    if !(separated && cell.trim_matches([' ', '\t']).is_empty()) {
        cells.push(trim_cell(&cell));
    }
    cells
}

fn trim_cell(cell: &str) -> String {
    cell.trim_matches([' ', '\t']).to_string()
}

/// Whether `line` has a pipe that is not escaped.
pub(crate) fn has_unescaped_pipe(line: &str) -> bool {
    let b = line.as_bytes();
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'\\' => i += 2,
            b'|' => return true,
            _ => i += 1,
        }
    }
    false
}

/// Reads a delimiter row (`| :-- | :-: | --: |`): returns the alignment of each column and
/// whether the row has a pipe.
pub(crate) fn delimiter_row(line: &str) -> Option<(Vec<Alignment>, bool)> {
    let has_pipe = line.contains('|');
    let mut alignments = Vec::new();
    for cell in split_row(line) {
        let b = cell.as_bytes();
        let left = b.first() == Some(&b':');
        let right = b.len() > usize::from(left) && b.last() == Some(&b':');
        let dashes = &b[usize::from(left)..b.len() - usize::from(right)];
        if dashes.is_empty() || dashes.iter().any(|&c| c != b'-') {
            return None;
        }
        alignments.push(match (left, right) {
            (true, true) => Alignment::Center,
            (true, false) => Alignment::Left,
            (false, true) => Alignment::Right,
            (false, false) => Alignment::None,
        });
    }
    (!alignments.is_empty()).then_some((alignments, has_pipe))
}

/// The task list item marker at the start of a paragraph's text (`[ ]`, `[x]` or `[X]`,
/// followed by a space, a tab or a line ending): whether it is checked.
pub(crate) fn task_marker(text: &str) -> Option<bool> {
    let b = text.as_bytes();
    if b.first() != Some(&b'[') || b.get(2) != Some(&b']') {
        return None;
    }
    let checked = match b.get(1)? {
        b' ' | b'\t' => false,
        b'x' | b'X' => true,
        _ => return None,
    };
    matches!(b.get(3), Some(b' ' | b'\t' | b'\n')).then_some(checked)
}

/// An extended autolink found in a text: its byte range and its URL.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Autolink {
    pub(crate) start: usize,
    pub(crate) end: usize,
    pub(crate) url: String,
}

fn is_domain_char(c: u8) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-' | b'.')
}

fn is_email_local_char(c: u8) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, b'.' | b'-' | b'_' | b'+')
}

/// The run of domain characters that a position is in, computed once per run.
#[derive(Default)]
struct DomainRun {
    /// The run covers `start..end`; `last_dot` is its last `.` before trailing dots.
    start: usize,
    end: usize,
    last_dot: Option<usize>,
    /// Neither of the last two segments (before trailing dots) has an underscore.
    tail_ok: bool,
}

impl DomainRun {
    fn at(&mut self, b: &[u8], from: usize) -> &DomainRun {
        if from >= self.start && from < self.end {
            return self;
        }
        let mut end = from;
        while end < b.len() && is_domain_char(b[end]) {
            end += 1;
        }
        let mut trimmed = end;
        while trimmed > from && b[trimmed - 1] == b'.' {
            trimmed -= 1;
        }
        let run = &b[from..trimmed];
        let last_dot = run.iter().rposition(|&c| c == b'.').map(|k| from + k);
        let mut segments = run.rsplit(|&c| c == b'.');
        let tail_ok = segments
            .by_ref()
            .take(2)
            .all(|segment| !segment.contains(&b'_'));
        *self = DomainRun {
            start: from,
            end,
            last_dot,
            tail_ok,
        };
        self
    }

    /// Whether the domain from `from` (inside this run) is valid: it has a period and no
    /// underscore in its last two segments.
    fn valid_from(&self, from: usize) -> bool {
        self.tail_ok && self.last_dot.is_some_and(|dot| dot >= from) && from < self.end
    }
}

/// The first space, `<` or end of the text from a position, computed once per stretch.
#[derive(Default)]
struct PathEnd {
    start: usize,
    end: usize,
}

impl PathEnd {
    fn at(&mut self, s: &str, from: usize) -> usize {
        if from >= self.start && from <= self.end && self.end > self.start {
            return self.end;
        }
        let end = s[from..]
            .char_indices()
            .find(|&(_, c)| c == '<' || is_unicode_whitespace(c))
            .map_or(s.len(), |(k, _)| from + k);
        *self = PathEnd { start: from, end };
        end
    }
}

/// Drops the trailing punctuation of an extended autolink (`?!.,:*_~`, `)` closing more
/// parentheses than the link opens, and a character reference like `&hl;`).
fn trim_link_end(b: &[u8], start: usize, mut end: usize) -> usize {
    let open = b[start..end].iter().filter(|&&c| c == b'(').count();
    let mut close = b[start..end].iter().filter(|&&c| c == b')').count();
    while end > start {
        match b[end - 1] {
            b'?' | b'!' | b'.' | b',' | b':' | b'*' | b'_' | b'~' => end -= 1,
            b')' if close > open => {
                close -= 1;
                end -= 1;
            }
            b';' => {
                let mut k = end - 1;
                while k > start && b[k - 1].is_ascii_alphanumeric() {
                    k -= 1;
                }
                if k < end - 1 && k > start && b[k - 1] == b'&' {
                    end = k - 1;
                } else {
                    break;
                }
            }
            _ => break,
        }
    }
    end
}

/// Whether an extended www or URL autolink may start at `i`: at the start of a line, after
/// whitespace, or after `*`, `_`, `~` or `(`. `start_ok` answers it for `i` = 0.
fn may_start_at(s: &str, i: usize, start_ok: bool) -> bool {
    match s[..i].chars().next_back() {
        None => start_ok,
        Some(c) => matches!(c, '*' | '_' | '~' | '(') || is_unicode_whitespace(c),
    }
}

/// The scheme of an extended URL autolink at `i` (`http://`, `https://` or `ftp://`, in any
/// case): its length.
fn scheme_at(b: &[u8], i: usize) -> Option<usize> {
    ["http://", "https://", "ftp://"]
        .iter()
        .find(|scheme| {
            b.len() - i >= scheme.len()
                && b[i..i + scheme.len()].eq_ignore_ascii_case(scheme.as_bytes())
        })
        .map(|scheme| scheme.len())
}

/// Finds the extended autolinks (`www.`, `http://`, `https://`, `ftp://` and email
/// addresses) in a text, in order and without overlaps. The time is linear in its length:
/// each run of domain characters and each stretch up to a space is scanned once.
pub(crate) fn find_autolinks(s: &str, start_ok: bool) -> Vec<Autolink> {
    let b = s.as_bytes();
    let mut links = Vec::new();
    let mut domains = DomainRun::default();
    let mut paths = PathEnd::default();
    // The end of the last link: an email address cannot reach back over it.
    let mut emitted = 0;
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        let found = match c {
            b'w' | b'W' | b'h' | b'H' | b'f' | b'F' if may_start_at(s, i, start_ok) => {
                if c == b'w' && b[i..].starts_with(b"www.") {
                    domains.at(b, i).valid_from(i).then(|| {
                        let end = trim_link_end(b, i, paths.at(s, i));
                        (i, end, format!("http://{}", &s[i..end]))
                    })
                } else if let Some(len) = scheme_at(b, i) {
                    let host = i + len;
                    (host < b.len() && domains.at(b, host).valid_from(host)).then(|| {
                        let end = trim_link_end(b, i, paths.at(s, i));
                        (i, end, s[i..end].to_string())
                    })
                } else {
                    None
                }
            }
            b'@' => email_at(b, i, emitted)
                .map(|(start, end)| (start, end, format!("mailto:{}", &s[start..end]))),
            _ => None,
        };
        match found {
            Some((start, end, url)) if end > start => {
                links.push(Autolink { start, end, url });
                emitted = end;
                i = end;
            }
            _ => i += 1,
        }
    }
    links
}

/// An email address around the `@` at `at`, whose local part starts at `floor` or later.
fn email_at(b: &[u8], at: usize, floor: usize) -> Option<(usize, usize)> {
    let mut start = at;
    while start > floor && is_email_local_char(b[start - 1]) {
        start -= 1;
    }
    if start == at {
        return None;
    }
    let mut end = at + 1;
    while end < b.len() && (b[end].is_ascii_alphanumeric() || matches!(b[end], b'-' | b'_' | b'.'))
    {
        end += 1;
    }
    while end > at + 1 && b[end - 1] == b'.' {
        end -= 1;
    }
    let domain = &b[at + 1..end];
    let valid = domain.first().is_some_and(|&c| c != b'.')
        && domain.contains(&b'.')
        && domain.last().is_some_and(|&c| c.is_ascii_alphanumeric());
    valid.then_some((start, end))
}

/// The tag names that the GFM tag filter disables.
const FILTERED_TAGS: &[&str] = &[
    "title",
    "textarea",
    "style",
    "xmp",
    "iframe",
    "noembed",
    "noframes",
    "script",
    "plaintext",
];

/// Writes raw HTML with the `<` of each opening or closing tag of a filtered element
/// (`<script>`, `</title>` and so on, in any case) written as `&lt;`.
pub(crate) fn push_filtered_html(out: &mut String, html: &str) {
    let b = html.as_bytes();
    let mut plain = 0;
    for (i, &c) in b.iter().enumerate() {
        if c != b'<' {
            continue;
        }
        let name_start = if b.get(i + 1) == Some(&b'/') {
            i + 2
        } else {
            i + 1
        };
        let filtered = FILTERED_TAGS.iter().any(|tag| {
            let name_end = name_start + tag.len();
            b.len() >= name_end
                && b[name_start..name_end].eq_ignore_ascii_case(tag.as_bytes())
                && b.get(name_end).is_none_or(|&c| {
                    matches!(c, b' ' | b'\t' | b'\n' | b'\r' | b'\x0c' | b'>' | b'/')
                })
        });
        if filtered {
            out.push_str(&html[plain..i]);
            out.push_str("&lt;");
            plain = i + 1;
        }
    }
    out.push_str(&html[plain..]);
}
