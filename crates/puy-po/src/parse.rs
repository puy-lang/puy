use crate::{
    Catalog, Comment, Entry, Header, MAX_ENTRIES, MAX_INPUT_BYTES, MAX_PLURAL_FORMS,
    MAX_STRING_BYTES, PoError, PoErrorKind, has_fuzzy_flag, plural::Rule,
};

#[derive(Clone, Copy)]
struct Position {
    line: usize,
    column: usize,
}

impl Position {
    fn error(self, kind: PoErrorKind) -> PoError {
        PoError {
            kind,
            line: self.line,
            column: self.column,
        }
    }
}

#[derive(Clone, Copy)]
struct Line<'a> {
    text: &'a str,
    start: Position,
}

impl<'a> Line<'a> {
    fn new(text: &'a str, line: usize) -> Self {
        Self {
            text: text.trim_end_matches('\r'),
            start: Position { line, column: 1 },
        }
    }

    fn at(self, offset: usize) -> Position {
        Position {
            column: self.start.column + self.text[..offset].chars().count(),
            ..self.start
        }
    }

    fn tail(self, offset: usize) -> Self {
        Self {
            text: &self.text[offset..],
            start: self.at(offset),
        }
    }

    fn trim_start(self) -> Self {
        self.tail(self.text.len() - self.text.trim_ascii_start().len())
    }
}

pub(super) fn catalog(src: &str) -> Result<Catalog, PoError> {
    if src.len() > MAX_INPUT_BYTES {
        return Err(Position { line: 1, column: 1 }.error(PoErrorKind::InputTooLarge));
    }
    let src = src.strip_prefix('\u{feff}').unwrap_or(src);
    let mut catalog = Catalog::default();
    let mut draft = Draft::default();
    let mut obsolete = Obsolete::default();
    for (index, raw) in src.lines().enumerate() {
        let line = Line::new(raw, index + 1).trim_start();
        if let Some(rest) = line.text.strip_prefix("#~") {
            draft.finish(src, &mut catalog)?;
            // The comments before an obsolete entry belong to it
            obsolete.draft.comments.append(&mut draft.comments);
            obsolete.line(line.tail(line.text.len() - rest.len()), &mut catalog);
            continue;
        }
        obsolete.finish(&mut catalog);
        match line.text.as_bytes().first() {
            None => draft.finish(src, &mut catalog)?,
            Some(b'#') => {
                draft.finish(src, &mut catalog)?;
                draft.comments.push(comment(line.text));
            }
            Some(b'"') => draft.continue_string(line)?,
            _ => {
                let (field, value) = field(line)?;
                if draft.msgid.is_some() && matches!(field, Field::Context | Field::Id) {
                    draft.finish(src, &mut catalog)?;
                }
                draft.start_string(field, line.start, value)?;
            }
        }
    }
    obsolete.finish(&mut catalog);
    draft.finish(src, &mut catalog)?;
    catalog.trailing_comments = draft.comments;
    Ok(catalog)
}

/// The obsolete entry being read (`#~` lines). A block that cannot be read is dropped up to the
/// next line that is not obsolete: the runtime skips obsolete entries, so they never fail a
/// catalog.
#[derive(Default)]
struct Obsolete<'a> {
    draft: Draft<'a>,
    broken: bool,
}

impl<'a> Obsolete<'a> {
    /// A line after its `#~` marker.
    fn line(&mut self, line: Line<'a>, catalog: &mut Catalog) {
        if self.broken {
            return;
        }
        if let Some(rest) = line.text.strip_prefix('|') {
            // `#~|` is the previous message of the next obsolete entry: it ends the one before
            if self.draft.msgid.is_some() {
                self.push(catalog);
            }
            let text = rest.strip_prefix(' ').unwrap_or(rest);
            self.draft.comments.push(Comment::Previous(text.to_owned()));
            return;
        }
        let line = line.trim_start();
        let result = match line.text.as_bytes().first() {
            None => Ok(()),
            Some(b'"') => self.draft.continue_string(line),
            _ => field(line).and_then(|(field, value)| {
                if self.draft.msgid.is_some() && matches!(field, Field::Context | Field::Id) {
                    self.push(catalog);
                }
                self.draft.start_string(field, line.start, value)
            }),
        };
        if result.is_err() {
            self.draft = Draft::default();
            self.broken = true;
        }
    }

    /// Ends the block at a line that is not obsolete.
    fn finish(&mut self, catalog: &mut Catalog) {
        if !self.broken {
            self.push(catalog);
        }
        self.draft = Draft::default();
        self.broken = false;
    }

    fn push(&mut self, catalog: &mut Catalog) {
        let draft = std::mem::take(&mut self.draft);
        if let Some(entry) = draft.entry() {
            catalog.obsolete.push(entry);
        }
    }
}

#[derive(Clone, Copy)]
enum Field {
    Context,
    Id,
    PluralId,
    Translation,
    PluralTranslation(usize),
}

fn field(line: Line<'_>) -> Result<(Field, Line<'_>), PoError> {
    let end = line
        .text
        .find(|ch: char| ch.is_ascii_whitespace() || matches!(ch, '[' | '"'))
        .unwrap_or(line.text.len());
    let rest = line.tail(end).trim_start();
    let field = match &line.text[..end] {
        "msgctxt" => Field::Context,
        "msgid" => Field::Id,
        "msgid_plural" => Field::PluralId,
        "msgstr" => {
            if let Some(indexed) = rest.text.strip_prefix('[') {
                let index_at = rest.tail(1);
                let (number, _) = indexed
                    .split_once(']')
                    .ok_or_else(|| index_at.start.error(PoErrorKind::InvalidEntry))?;
                let index = parse_unsigned(number)
                    .filter(|&value| value < MAX_PLURAL_FORMS)
                    .ok_or_else(|| index_at.start.error(PoErrorKind::InvalidEntry))?;
                return Ok((
                    Field::PluralTranslation(index),
                    rest.tail(number.len() + 2).trim_start(),
                ));
            }
            Field::Translation
        }
        _ => return Err(line.start.error(PoErrorKind::InvalidEntry)),
    };
    Ok((field, rest))
}

fn parse_unsigned(text: &str) -> Option<usize> {
    if text.bytes().all(|byte| byte.is_ascii_digit()) {
        text.parse().ok()
    } else {
        None
    }
}

fn comment(line: &str) -> Comment {
    let (marker, text) = match line.as_bytes().get(1) {
        Some(marker @ (b'.' | b':' | b',' | b'|')) => (*marker, &line[2..]),
        _ => (b' ', &line[1..]),
    };
    let text = text.strip_prefix(' ').unwrap_or(text);
    match marker {
        b'.' => Comment::Extracted(text.to_owned()),
        b':' => Comment::Reference(text.to_owned()),
        b'|' => Comment::Previous(text.to_owned()),
        b',' => Comment::Flags(
            text.split(',')
                .map(str::trim_ascii)
                .filter(|flag| !flag.is_empty())
                .map(str::to_owned)
                .collect(),
        ),
        _ => Comment::Translator(text.to_owned()),
    }
}

#[derive(Default)]
struct Draft<'a> {
    start: Option<Position>,
    id_at: Option<Position>,
    context: Option<Text<'a>>,
    msgid: Option<Text<'a>>,
    plural_id: Option<Text<'a>>,
    translations: Vec<Option<Text<'a>>>,
    comments: Vec<Comment>,
    active: Option<Field>,
}

impl<'a> Draft<'a> {
    fn start_string(&mut self, field: Field, at: Position, value: Line<'a>) -> Result<(), PoError> {
        let invalid = || at.error(PoErrorKind::InvalidEntry);
        let target = match field {
            Field::Context if self.start.is_none() => &mut self.context,
            Field::Id if self.msgid.is_none() => {
                self.id_at = Some(at);
                &mut self.msgid
            }
            Field::PluralId
                if self.msgid.is_some()
                    && self.plural_id.is_none()
                    && self.translations.is_empty() =>
            {
                &mut self.plural_id
            }
            Field::Translation
                if self.msgid.is_some()
                    && self.plural_id.is_none()
                    && self.translations.is_empty() =>
            {
                self.translations.push(None);
                &mut self.translations[0]
            }
            Field::PluralTranslation(index) if self.plural_id.is_some() => {
                if self.translations.len() <= index {
                    self.translations.resize_with(index + 1, || None);
                }
                &mut self.translations[index]
            }
            _ => return Err(invalid()),
        };
        if target.is_some() {
            return Err(invalid());
        }
        let mut text = Text {
            value: String::new(),
            origin: value,
        };
        text.append(value)?;
        *target = Some(text);
        self.active = Some(field);
        self.start.get_or_insert(at);
        Ok(())
    }

    fn continue_string(&mut self, line: Line<'a>) -> Result<(), PoError> {
        let text = match self.active {
            Some(Field::Context) => self.context.as_mut(),
            Some(Field::Id) => self.msgid.as_mut(),
            Some(Field::PluralId) => self.plural_id.as_mut(),
            Some(Field::Translation) => self.translations[0].as_mut(),
            Some(Field::PluralTranslation(index)) => self.translations[index].as_mut(),
            None => None,
        }
        .ok_or_else(|| line.start.error(PoErrorKind::InvalidEntry))?;
        text.append(line)
    }

    fn finish(&mut self, src: &str, catalog: &mut Catalog) -> Result<(), PoError> {
        let Some(start) = self.start else {
            return Ok(());
        };
        check_entry_count(catalog.entries.len(), start)?;
        let draft = std::mem::take(self);
        let invalid = || start.error(PoErrorKind::InvalidEntry);
        let msgid = draft.msgid.ok_or_else(invalid)?.value;
        if draft.translations.is_empty() {
            return Err(invalid());
        }

        let context = draft.context.map(|text| text.value);
        let messages = match &context {
            Some(context) => catalog
                .contextual_messages
                .entry(context.clone())
                .or_default(),
            None => &mut catalog.messages,
        };
        if messages
            .insert(msgid.clone(), catalog.entries.len())
            .is_some()
        {
            return Err(draft
                .id_at
                .unwrap_or(start)
                .error(PoErrorKind::DuplicateKey));
        }
        if context.is_none() && msgid.is_empty() {
            let value = draft.translations[0]
                .as_ref()
                .filter(|_| draft.plural_id.is_none())
                .ok_or_else(invalid)?;
            catalog.header = header(&value.value)
                .map_err(|(kind, offset)| value.source_position(src, offset).error(kind))?;
        }

        let fuzzy = has_fuzzy_flag(&draft.comments);
        catalog.entries.push(Entry {
            context,
            msgid,
            msgid_plural: draft.plural_id.map(|text| text.value),
            translations: draft
                .translations
                .into_iter()
                .map(|form| form.map(|text| text.value))
                .collect(),
            comments: draft.comments,
            line: start.line,
            fuzzy,
        });
        Ok(())
    }
}

impl Draft<'_> {
    /// The finished obsolete entry, or `None` when it lacks a message ID or a translation.
    fn entry(self) -> Option<Entry> {
        let start = self.start?;
        let msgid = self.msgid?.value;
        if self.translations.is_empty() {
            return None;
        }
        let mut entry = Entry::new(
            self.context.map(|text| text.value),
            msgid,
            self.plural_id.map(|text| text.value),
            self.translations
                .into_iter()
                .map(|form| form.map(|text| text.value))
                .collect(),
            self.comments,
        );
        entry.line = start.line;
        Some(entry)
    }
}

fn check_entry_count(count: usize, at: Position) -> Result<(), PoError> {
    if count >= MAX_ENTRIES {
        return Err(at.error(PoErrorKind::TooManyEntries));
    }
    Ok(())
}

struct Text<'a> {
    value: String,
    origin: Line<'a>,
}

impl Text<'_> {
    fn append(&mut self, line: Line<'_>) -> Result<(), PoError> {
        read_quotes(line, |ch, at| {
            if self.value.len() + ch.len_utf8() > MAX_STRING_BYTES {
                return Err(at.error(PoErrorKind::StringTooLong));
            }
            self.value.push(ch);
            Ok(())
        })?;
        Ok(())
    }

    // Resolve decoded header offsets only when reporting an error, without a map per character.
    fn source_position(&self, src: &str, offset: usize) -> Position {
        let mut decoded = 0;
        let mut location = None;
        let mut visit = |ch: char, at: Position| {
            if decoded <= offset && offset < decoded + ch.len_utf8() {
                location = Some(at);
                return Err(at.error(PoErrorKind::InvalidEntry));
            }
            decoded += ch.len_utf8();
            Ok(())
        };
        let mut last = self.origin.start;
        let continued = src
            .lines()
            .enumerate()
            .skip(self.origin.start.line)
            .map(|(index, raw)| Line::new(raw, index + 1).trim_start())
            .take_while(|line| line.text.starts_with('"'));
        for line in std::iter::once(self.origin).chain(continued) {
            match read_quotes(line, &mut visit) {
                Ok(end) => last = end,
                Err(_) => break,
            }
        }
        location.unwrap_or(last)
    }
}

fn read_quotes(
    line: Line<'_>,
    mut visit: impl FnMut(char, Position) -> Result<(), PoError>,
) -> Result<Position, PoError> {
    let mut chars = line.text.chars().peekable();
    let mut at = line.start;
    let mut closing = None;
    while chars.peek().is_some() {
        if chars.peek().is_some_and(|ch| ch.is_ascii_whitespace()) {
            chars.next();
            at.column += 1;
            continue;
        }
        if chars.next() != Some('"') {
            return Err(at.error(PoErrorKind::ExpectedString));
        }
        at.column += 1;
        loop {
            let Some(ch) = chars.next() else {
                return Err(at.error(PoErrorKind::UnterminatedString));
            };
            let character_at = at;
            at.column += 1;
            match ch {
                '"' => {
                    closing = Some(character_at);
                    break;
                }
                '\\' => {
                    let Some(decoded) = chars.next().and_then(decode_escape) else {
                        return Err(character_at.error(PoErrorKind::InvalidEscape));
                    };
                    visit(decoded, character_at)?;
                    at.column += 1;
                }
                _ => visit(ch, character_at)?,
            }
        }
    }
    closing.ok_or_else(|| line.start.error(PoErrorKind::ExpectedString))
}

pub(super) const ESCAPES: [(char, char); 5] = [
    ('n', '\n'),
    ('t', '\t'),
    ('r', '\r'),
    ('"', '"'),
    ('\\', '\\'),
];

fn decode_escape(escaped: char) -> Option<char> {
    ESCAPES
        .into_iter()
        .find_map(|(code, decoded)| (escaped == code).then_some(decoded))
}

type HeaderError = (PoErrorKind, usize);

fn header(text: &str) -> Result<Header, HeaderError> {
    let mut result = Header::default();
    let mut line_offset = 0;
    for line in text.split_inclusive('\n') {
        if let Some((name, value)) = line.split_once(':') {
            let offset = line_offset + name.len() + 1;
            let name = name.trim_ascii();
            if name.eq_ignore_ascii_case("Content-Type") {
                check_charset(value)
                    .map_err(|at| (PoErrorKind::UnsupportedCharset, offset + at))?;
            } else if name.eq_ignore_ascii_case("Language") {
                result.language = Some(value.trim_ascii().to_owned());
            } else if name.eq_ignore_ascii_case("Plural-Forms") {
                if result.plural.is_some() {
                    return Err((PoErrorKind::InvalidPluralForms, line_offset));
                }
                result.plural =
                    Some(plural_forms(value).map_err(|(kind, at)| (kind, offset + at))?);
            }
        }
        line_offset += line.len();
    }
    Ok(result)
}

fn check_charset(value: &str) -> Result<(), usize> {
    let mut offset = 0;
    for part in value.split_inclusive(';') {
        if let Some((name, charset)) = part.trim_ascii_end().trim_end_matches(';').split_once('=')
            && name.trim_ascii().eq_ignore_ascii_case("charset")
        {
            let trimmed = charset.trim_ascii();
            let label = trimmed
                .strip_prefix('"')
                .and_then(|inner| inner.strip_suffix('"'))
                .unwrap_or(trimmed);
            if !label.eq_ignore_ascii_case("UTF-8") {
                return Err(
                    offset + name.len() + 1 + charset.len() - charset.trim_ascii_start().len()
                );
            }
        }
        offset += part.len();
    }
    Ok(())
}

fn plural_forms(input: &str) -> Result<Rule, HeaderError> {
    let mut count = None;
    let mut expression = None;
    let mut offset = 0;
    for part in input.split_inclusive(';') {
        if part.trim_ascii().is_empty() {
            break;
        }
        let (name, value) = part
            .strip_suffix(';')
            .unwrap_or(part)
            .split_once('=')
            .ok_or((PoErrorKind::InvalidPluralForms, offset))?;
        let value_start = offset + name.len() + 1 + value.len() - value.trim_ascii_start().len();
        let value = value.trim_ascii();
        match name.trim_ascii() {
            "nplurals" if count.is_none() => {
                count = Some(
                    parse_unsigned(value)
                        .filter(|value| (1..=MAX_PLURAL_FORMS).contains(value))
                        .ok_or((PoErrorKind::InvalidPluralForms, value_start))?,
                );
            }
            "plural" if expression.is_none() => expression = Some((value, value_start)),
            _ => return Err((PoErrorKind::InvalidPluralForms, offset)),
        }
        offset += part.len();
    }
    let count = count.ok_or((PoErrorKind::InvalidPluralForms, offset))?;
    let (expression, at) = expression.ok_or((PoErrorKind::InvalidPluralForms, offset))?;
    Rule::parse(count, expression).map_err(|(kind, offset)| (kind, at + offset))
}

#[cfg(test)]
mod tests {
    use super::*;

    // A million complete entries cannot fit inside the separate input byte limit.
    #[test]
    fn rejects_entry_count_above_limit() {
        let at = Position { line: 4, column: 3 };
        assert!(check_entry_count(999_999, at).is_ok());
        assert_eq!(
            check_entry_count(1_000_000, at),
            Err(PoError {
                kind: PoErrorKind::TooManyEntries,
                line: 4,
                column: 3
            })
        );
    }
}
