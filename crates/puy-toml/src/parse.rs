//! The parser of TOML 1.0: one pass over the source, building the tree as it goes.
//!
//! Arrays and inline tables are read with a stack of the open ones (no recursion), bounded by
//! [`MAX_DEPTH`]; tables made by headers and dotted keys are reached from the root by indexes,
//! so the parser holds no borrow.

use crate::{Array, Date, Datetime, Error, Item, MAX_DEPTH, Origin, Table, Time, Value};

type Result<T> = std::result::Result<T, Error>;

/// An array or an inline table being read: what is read of it, where it starts and its depth
/// (for a table, also the key of the value being read).
enum Open {
    Array {
        items: Vec<Item>,
        offset: usize,
        depth: usize,
    },
    Table {
        table: Table,
        key: Vec<KeyPart>,
        offset: usize,
        depth: usize,
    },
}

/// One part of a dotted key, with its byte offset and the offset just past it.
struct KeyPart {
    name: String,
    offset: usize,
    end: usize,
}

impl KeyPart {
    fn range(&self) -> std::ops::Range<usize> {
        self.offset..self.end
    }
}

struct Parser<'a> {
    src: &'a str,
    bytes: &'a [u8],
    pos: usize,
    root: Table,
    /// The indexes of the keys from the root to the table the key/value pairs go to (the last
    /// element of an array of tables is entered on the way)
    current: Vec<usize>,
    /// The names of those keys (for the messages)
    current_names: Vec<String>,
    /// The depth of that table (the root is 1)
    current_depth: usize,
}

pub(crate) fn parse(source: &str) -> Result<Table> {
    let mut p = Parser {
        src: source,
        bytes: source.as_bytes(),
        pos: 0,
        root: Table::new(Origin::Root),
        current: Vec::new(),
        current_names: Vec::new(),
        current_depth: 1,
    };
    if source.starts_with('\u{feff}') {
        p.pos = '\u{feff}'.len_utf8();
    }
    p.document()?;
    Ok(p.root)
}

fn is_bare(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_' || b == b'-'
}

/// Whether `c` may not appear as itself in a string or a comment (tab is allowed).
fn is_control(c: char) -> bool {
    (c < ' ' && c != '\t') || c == '\u{7f}'
}

/// A key as the messages show it: the parts joined with dots, a part that is not bare quoted.
fn shown_key<'k>(parts: impl IntoIterator<Item = &'k str>) -> String {
    let mut out = String::new();
    for (i, part) in parts.into_iter().enumerate() {
        if i > 0 {
            out.push('.');
        }
        if !part.is_empty() && part.bytes().all(is_bare) {
            out.push_str(part);
        } else {
            out.push('"');
            for c in part.chars() {
                match c {
                    '"' => out.push_str("\\\""),
                    '\\' => out.push_str("\\\\"),
                    c if is_control(c) || c == '\t' => {
                        out.push_str(&format!("\\u{:04X}", c as u32));
                    }
                    c => out.push(c),
                }
            }
            out.push('"');
        }
    }
    out
}

/// The table at the entry `i` of `t`: the value when it is a table, the last element when it
/// is an array of tables (made by `[[…]]`, so never empty).
fn child_table(t: &mut Table, i: usize) -> Option<&mut Table> {
    match &mut t.entry_mut(i).value {
        Value::Table(child) => Some(child),
        Value::Array(a) if a.of_tables => match a.items.last_mut() {
            Some(Item {
                value: Value::Table(child),
                ..
            }) => Some(child),
            _ => None,
        },
        _ => None,
    }
}

/// Makes the tables a dotted key made inside an inline table part of it (they cannot be
/// extended once the braces close).
fn freeze_inline(t: &mut Table) {
    t.origin = Origin::Inline;
    for item in t.entries_mut() {
        if let Value::Table(child) = &mut item.value
            && child.origin == Origin::Dotted
        {
            freeze_inline(child);
        }
    }
}

/// Checks that `digits` (the underscores kept) is digits of `radix` with each underscore
/// between two digits.
fn digits_ok(digits: &str, radix: u32) -> bool {
    let b = digits.as_bytes();
    !b.is_empty()
        && b[0] != b'_'
        && b[b.len() - 1] != b'_'
        && !digits.contains("__")
        && digits.chars().all(|c| c == '_' || c.is_digit(radix))
}

fn days_in_month(year: u16, month: u8) -> u8 {
    match month {
        4 | 6 | 9 | 11 => 30,
        2 if (year.is_multiple_of(4) && !year.is_multiple_of(100)) || year.is_multiple_of(400) => {
            29
        }
        2 => 28,
        _ => 31,
    }
}

impl<'a> Parser<'a> {
    fn error(&self, offset: usize, message: impl Into<String>) -> Error {
        Error::at(self.src, offset, message.into())
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn peek_at(&self, n: usize) -> Option<u8> {
        self.bytes.get(self.pos + n).copied()
    }

    fn next_char(&self) -> Option<char> {
        self.src[self.pos..].chars().next()
    }

    fn skip_ws(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\t')) {
            self.pos += 1;
        }
    }

    /// Reads a line ending (LF or CR LF) if there is one; a CR without LF is an error.
    fn newline(&mut self) -> Result<bool> {
        match self.peek() {
            Some(b'\n') => {
                self.pos += 1;
                Ok(true)
            }
            Some(b'\r') if self.peek_at(1) == Some(b'\n') => {
                self.pos += 2;
                Ok(true)
            }
            Some(b'\r') => Err(self.error(
                self.pos,
                "a carriage return must be followed by a line feed",
            )),
            _ => Ok(false),
        }
    }

    /// Reads a comment if there is one, up to (not including) the line ending.
    fn comment(&mut self) -> Result<()> {
        if self.peek() != Some(b'#') {
            return Ok(());
        }
        self.pos += 1;
        while let Some(c) = self.next_char() {
            if c == '\n' || (c == '\r' && self.peek_at(1) == Some(b'\n')) {
                break;
            }
            if is_control(c) {
                return Err(self.error(
                    self.pos,
                    format!("control character U+{:04X} in a comment", c as u32),
                ));
            }
            self.pos += c.len_utf8();
        }
        Ok(())
    }

    /// After a key/value pair or a header: spaces, a comment, then a line ending or the end.
    fn end_of_line(&mut self) -> Result<()> {
        self.skip_ws();
        self.comment()?;
        if self.pos == self.bytes.len() || self.newline()? {
            Ok(())
        } else {
            Err(self.error(self.pos, "expected the end of the line"))
        }
    }

    /// Spaces, line endings and comments (inside an array).
    fn skip_blank(&mut self) -> Result<()> {
        loop {
            self.skip_ws();
            self.comment()?;
            if !self.newline()? {
                return Ok(());
            }
        }
    }

    fn document(&mut self) -> Result<()> {
        loop {
            self.skip_ws();
            match self.peek() {
                None => return Ok(()),
                Some(b'#') => self.end_of_line()?,
                Some(b'\n' | b'\r') => {
                    self.newline()?;
                }
                Some(b'[') => {
                    self.header()?;
                    self.end_of_line()?;
                }
                Some(_) => {
                    self.key_value()?;
                    self.end_of_line()?;
                }
            }
        }
    }

    // ---- keys ----

    fn simple_key(&mut self) -> Result<KeyPart> {
        let offset = self.pos;
        let name = match self.peek() {
            Some(b'"') => self.basic_string()?,
            Some(b'\'') => self.literal_string()?,
            Some(b) if is_bare(b) => {
                while self.peek().is_some_and(is_bare) {
                    self.pos += 1;
                }
                self.src[offset..self.pos].to_string()
            }
            _ => return Err(self.error(self.pos, "expected a key")),
        };
        Ok(KeyPart {
            name,
            offset,
            end: self.pos,
        })
    }

    fn key(&mut self) -> Result<Vec<KeyPart>> {
        let mut parts = Vec::new();
        loop {
            self.skip_ws();
            parts.push(self.simple_key()?);
            self.skip_ws();
            if self.peek() == Some(b'.') {
                self.pos += 1;
            } else {
                return Ok(parts);
            }
        }
    }

    // ---- key/value pairs and headers ----

    fn key_value(&mut self) -> Result<()> {
        let parts = self.key()?;
        if self.peek() != Some(b'=') {
            return Err(self.error(self.pos, "expected '=' after a key"));
        }
        self.pos += 1;
        self.skip_ws();
        let value = self.value(self.current_depth + parts.len())?;
        let mut names = self.current_names.clone();
        let mut t = &mut self.root;
        for &i in &self.current {
            t = child_table(t, i).expect("the current table was checked when its header was read");
        }
        insert_dotted(self.src, t, &mut names, self.current_depth, &parts, value)
    }

    fn header(&mut self) -> Result<()> {
        self.pos += 1;
        let array = self.peek() == Some(b'[');
        if array {
            self.pos += 1;
        }
        let parts = self.key()?;
        if self.peek() != Some(b']') || (array && self.peek_at(1) != Some(b']')) {
            let expected = if array {
                "expected ']]' after the header"
            } else {
                "expected ']' after the header"
            };
            return Err(self.error(self.pos, expected));
        }
        self.pos += if array { 2 } else { 1 };
        let src = self.src;
        let error = |offset: usize, message: String| Error::at(src, offset, message);
        let mut current = Vec::new();
        let mut names: Vec<String> = Vec::new();
        let mut depth = 1;
        let mut t = &mut self.root;
        let (last, init) = parts.split_last().expect("a key has at least one part");
        for part in init {
            names.push(part.name.clone());
            let i = match t.position(&part.name) {
                Some(i) => i,
                None => {
                    let item = Item {
                        value: Value::Table(Table::new(Origin::Implicit)),
                        offset: part.offset,
                    };
                    t.push(part.name.clone(), part.range(), item)
                }
            };
            match &t.entry_mut(i).value {
                Value::Table(child) if child.origin == Origin::Inline => {
                    return Err(error(
                        part.offset,
                        format!(
                            "`{}` is an inline table and cannot be extended",
                            shown_key(names.iter().map(String::as_str))
                        ),
                    ));
                }
                Value::Table(_) => depth += 1,
                Value::Array(a) if a.of_tables => depth += 2,
                _ => {
                    return Err(error(
                        part.offset,
                        format!(
                            "`{}` is not a table",
                            shown_key(names.iter().map(String::as_str))
                        ),
                    ));
                }
            }
            // Checked at each part, so that a long header makes no table past the limit
            if depth > MAX_DEPTH {
                return Err(error(
                    part.offset,
                    format!("maximum nesting depth of {MAX_DEPTH} exceeded"),
                ));
            }
            current.push(i);
            t = child_table(t, i).expect("checked above");
        }
        names.push(last.name.clone());
        let shown = shown_key(names.iter().map(String::as_str));
        depth += if array { 2 } else { 1 };
        if depth > MAX_DEPTH {
            return Err(error(
                last.offset,
                format!("maximum nesting depth of {MAX_DEPTH} exceeded"),
            ));
        }
        let i = match (t.position(&last.name), array) {
            (None, false) => {
                let item = Item {
                    value: Value::Table(Table::new(Origin::Header)),
                    offset: last.offset,
                };
                t.push(last.name.clone(), last.range(), item)
            }
            (None, true) => {
                let element = Item {
                    value: Value::Table(Table::new(Origin::ArrayElement)),
                    offset: last.offset,
                };
                let a = Array {
                    items: vec![element],
                    of_tables: true,
                };
                t.push(
                    last.name.clone(),
                    last.range(),
                    Item {
                        value: Value::Array(a),
                        offset: last.offset,
                    },
                )
            }
            (Some(i), false) => {
                match &mut t.entry_mut(i).value {
                    Value::Table(child) if child.origin == Origin::Implicit => {
                        child.origin = Origin::Header
                    }
                    Value::Table(child) if child.origin == Origin::Inline => {
                        return Err(error(
                            last.offset,
                            format!("`{shown}` is an inline table and cannot be extended"),
                        ));
                    }
                    Value::Table(_) => {
                        return Err(error(
                            last.offset,
                            format!("table `{shown}` is already defined"),
                        ));
                    }
                    Value::Array(a) if a.of_tables => {
                        return Err(error(
                            last.offset,
                            format!("`{shown}` is already defined as an array of tables"),
                        ));
                    }
                    _ => {
                        return Err(error(
                            last.offset,
                            format!("key `{shown}` is already defined"),
                        ));
                    }
                }
                i
            }
            (Some(i), true) => {
                match &mut t.entry_mut(i).value {
                    Value::Array(a) if a.of_tables => a.items.push(Item {
                        value: Value::Table(Table::new(Origin::ArrayElement)),
                        offset: last.offset,
                    }),
                    Value::Array(_) => {
                        return Err(error(
                            last.offset,
                            format!(
                                "`{shown}` is an array of values and cannot be extended with `[[…]]`"
                            ),
                        ));
                    }
                    Value::Table(_) => {
                        return Err(error(
                            last.offset,
                            format!("`{shown}` is already defined as a table"),
                        ));
                    }
                    _ => {
                        return Err(error(
                            last.offset,
                            format!("key `{shown}` is already defined"),
                        ));
                    }
                }
                i
            }
        };
        current.push(i);
        self.current = current;
        self.current_names = names;
        self.current_depth = depth;
        Ok(())
    }

    // ---- values ----

    /// A value; `depth` is the depth it has when it is an array or an inline table.
    ///
    /// Arrays and inline tables are read with a stack of the open ones (no recursion), so that
    /// deep nesting takes no stack of Rust.
    fn value(&mut self, depth: usize) -> Result<Item> {
        let mut open: Vec<Open> = Vec::new();
        // The depth of the next value, when it is an array or an inline table
        let mut next_depth = depth;
        loop {
            let offset = self.pos;
            let mut done = match self.peek() {
                Some(b'[') => {
                    self.check_depth(next_depth)?;
                    self.pos += 1;
                    self.skip_blank()?;
                    if self.peek() == Some(b']') {
                        self.pos += 1;
                        Item {
                            value: Value::Array(Array::default()),
                            offset,
                        }
                    } else {
                        open.push(Open::Array {
                            items: Vec::new(),
                            offset,
                            depth: next_depth,
                        });
                        next_depth += 1;
                        continue;
                    }
                }
                Some(b'{') => {
                    self.check_depth(next_depth)?;
                    self.pos += 1;
                    self.skip_ws();
                    if self.peek() == Some(b'}') {
                        self.pos += 1;
                        Item {
                            value: Value::Table(Table::new(Origin::Inline)),
                            offset,
                        }
                    } else {
                        let key = self.inline_key()?;
                        let table_depth = next_depth;
                        next_depth = table_depth + key.len();
                        open.push(Open::Table {
                            table: Table::new(Origin::Inline),
                            key,
                            offset,
                            depth: table_depth,
                        });
                        continue;
                    }
                }
                _ => Item {
                    value: self.scalar()?,
                    offset,
                },
            };
            // Put the value in the array or table open around it; close those that end
            loop {
                match open.last_mut() {
                    None => return Ok(done),
                    Some(Open::Array { items, depth, .. }) => {
                        items.push(done);
                        let element_depth = *depth + 1;
                        self.skip_blank()?;
                        let more = match self.peek() {
                            Some(b',') => {
                                self.pos += 1;
                                self.skip_blank()?;
                                self.peek() != Some(b']')
                            }
                            Some(b']') => false,
                            _ => {
                                return Err(self.error(self.pos, "expected ',' or ']' in an array"));
                            }
                        };
                        if more {
                            next_depth = element_depth;
                            break;
                        }
                        self.pos += 1;
                        let Some(Open::Array { items, offset, .. }) = open.pop() else {
                            unreachable!("the last one is an array");
                        };
                        done = Item {
                            value: Value::Array(Array {
                                items,
                                of_tables: false,
                            }),
                            offset,
                        };
                    }
                    Some(Open::Table {
                        table, key, depth, ..
                    }) => {
                        // The names are relative to the inline table (its own key is not known)
                        insert_dotted(self.src, table, &mut Vec::new(), *depth, key, done)?;
                        self.skip_ws();
                        match self.peek() {
                            Some(b',') => {
                                self.pos += 1;
                                let table_depth = *depth;
                                *key = self.inline_key()?;
                                next_depth = table_depth + key.len();
                                break;
                            }
                            Some(b'}') => {
                                self.pos += 1;
                                let Some(Open::Table {
                                    mut table, offset, ..
                                }) = open.pop()
                                else {
                                    unreachable!("the last one is a table");
                                };
                                freeze_inline(&mut table);
                                done = Item {
                                    value: Value::Table(table),
                                    offset,
                                };
                            }
                            _ => {
                                return Err(
                                    self.error(self.pos, "expected ',' or '}' in an inline table")
                                );
                            }
                        }
                    }
                }
            }
        }
    }

    /// The key of a pair in an inline table, up to the value after `=`.
    fn inline_key(&mut self) -> Result<Vec<KeyPart>> {
        let parts = self.key()?;
        if self.peek() != Some(b'=') {
            return Err(self.error(self.pos, "expected '=' after a key"));
        }
        self.pos += 1;
        self.skip_ws();
        Ok(parts)
    }

    /// A value that is not an array or an inline table.
    fn scalar(&mut self) -> Result<Value> {
        Ok(match self.peek() {
            Some(b'"') if self.src[self.pos..].starts_with("\"\"\"") => {
                Value::String(self.multiline_basic_string()?)
            }
            Some(b'"') => Value::String(self.basic_string()?),
            Some(b'\'') if self.src[self.pos..].starts_with("'''") => {
                Value::String(self.multiline_literal_string()?)
            }
            Some(b'\'') => Value::String(self.literal_string()?),
            Some(b't') if self.src[self.pos..].starts_with("true") => {
                self.pos += 4;
                Value::Boolean(true)
            }
            Some(b'f') if self.src[self.pos..].starts_with("false") => {
                self.pos += 5;
                Value::Boolean(false)
            }
            Some(b) if b.is_ascii_digit() && self.is_date() => Value::Datetime(self.datetime()?),
            Some(b) if b.is_ascii_digit() && self.is_time() => Value::Datetime(Datetime {
                date: None,
                time: Some(self.time()?),
                offset: None,
            }),
            Some(b'0'..=b'9' | b'+' | b'-' | b'i' | b'n') => self.number()?,
            _ => return Err(self.error(self.pos, "expected a value")),
        })
    }

    fn check_depth(&self, depth: usize) -> Result<()> {
        if depth > MAX_DEPTH {
            Err(self.error(
                self.pos,
                format!("maximum nesting depth of {MAX_DEPTH} exceeded"),
            ))
        } else {
            Ok(())
        }
    }

    // ---- strings ----

    fn escape(&mut self, out: &mut String) -> Result<()> {
        let start = self.pos;
        self.pos += 1;
        let c = match self.peek() {
            Some(b'b') => '\u{8}',
            Some(b't') => '\t',
            Some(b'n') => '\n',
            Some(b'f') => '\u{c}',
            Some(b'r') => '\r',
            Some(b'"') => '"',
            Some(b'\\') => '\\',
            Some(b @ (b'u' | b'U')) => {
                let n = if b == b'u' { 4 } else { 8 };
                let hex = self.src.get(self.pos + 1..self.pos + 1 + n).unwrap_or("");
                if hex.len() != n || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
                    return Err(self.error(start, "invalid escape sequence"));
                }
                let code = u32::from_str_radix(hex, 16).expect("hex digits");
                let Some(c) = char::from_u32(code) else {
                    return Err(
                        self.error(start, "invalid Unicode scalar value in an escape sequence")
                    );
                };
                self.pos += n;
                c
            }
            _ => return Err(self.error(start, "invalid escape sequence")),
        };
        self.pos += 1;
        out.push(c);
        Ok(())
    }

    fn control_error(&self, c: char) -> Error {
        self.error(
            self.pos,
            format!("control character U+{:04X} in a string", c as u32),
        )
    }

    fn basic_string(&mut self) -> Result<String> {
        let start = self.pos;
        self.pos += 1;
        let mut out = String::new();
        loop {
            match self.next_char() {
                None | Some('\n' | '\r') => return Err(self.error(start, "unterminated string")),
                Some('"') => {
                    self.pos += 1;
                    return Ok(out);
                }
                Some('\\') => self.escape(&mut out)?,
                Some(c) if is_control(c) => return Err(self.control_error(c)),
                Some(c) => {
                    out.push(c);
                    self.pos += c.len_utf8();
                }
            }
        }
    }

    fn literal_string(&mut self) -> Result<String> {
        let start = self.pos;
        self.pos += 1;
        let mut out = String::new();
        loop {
            match self.next_char() {
                None | Some('\n' | '\r') => return Err(self.error(start, "unterminated string")),
                Some('\'') => {
                    self.pos += 1;
                    return Ok(out);
                }
                Some(c) if is_control(c) => return Err(self.control_error(c)),
                Some(c) => {
                    out.push(c);
                    self.pos += c.len_utf8();
                }
            }
        }
    }

    /// The closing of a multi-line string at a run of `quote`: with 3 to 5 quotes, the first ones
    /// beyond 3 go to `out` and the string ends (`true`); fewer go to `out` as they are.
    fn closing(&mut self, quote: u8, out: &mut String) -> Result<bool> {
        let mut n = 0;
        while self.peek_at(n) == Some(quote) {
            n += 1;
        }
        if n < 3 {
            for _ in 0..n {
                out.push(quote as char);
            }
            self.pos += n;
            return Ok(false);
        }
        if n > 5 {
            return Err(self.error(
                self.pos + 5,
                "too many quotes at the end of a multi-line string",
            ));
        }
        for _ in 3..n {
            out.push(quote as char);
        }
        self.pos += n;
        Ok(true)
    }

    fn multiline_basic_string(&mut self) -> Result<String> {
        let start = self.pos;
        self.pos += 3;
        self.newline()?;
        let mut out = String::new();
        loop {
            match self.next_char() {
                None => return Err(self.error(start, "unterminated string")),
                Some('"') => {
                    if self.closing(b'"', &mut out)? {
                        return Ok(out);
                    }
                }
                Some('\\') => {
                    // A backslash at the end of a line trims the spaces and line endings after it
                    let mut ahead = self.pos + 1;
                    while matches!(self.bytes.get(ahead), Some(b' ' | b'\t')) {
                        ahead += 1;
                    }
                    let at_line_end = match self.bytes.get(ahead) {
                        Some(b'\n') => true,
                        Some(b'\r') => self.bytes.get(ahead + 1) == Some(&b'\n'),
                        _ => false,
                    };
                    if at_line_end {
                        self.pos = ahead;
                        loop {
                            self.skip_ws();
                            if !self.newline()? {
                                break;
                            }
                        }
                    } else {
                        self.escape(&mut out)?;
                    }
                }
                Some('\n' | '\r') => {
                    self.newline()?;
                    out.push('\n');
                }
                Some(c) if is_control(c) => return Err(self.control_error(c)),
                Some(c) => {
                    out.push(c);
                    self.pos += c.len_utf8();
                }
            }
        }
    }

    fn multiline_literal_string(&mut self) -> Result<String> {
        let start = self.pos;
        self.pos += 3;
        self.newline()?;
        let mut out = String::new();
        loop {
            match self.next_char() {
                None => return Err(self.error(start, "unterminated string")),
                Some('\'') => {
                    if self.closing(b'\'', &mut out)? {
                        return Ok(out);
                    }
                }
                Some('\n' | '\r') => {
                    self.newline()?;
                    out.push('\n');
                }
                Some(c) if is_control(c) => return Err(self.control_error(c)),
                Some(c) => {
                    out.push(c);
                    self.pos += c.len_utf8();
                }
            }
        }
    }

    // ---- numbers ----

    fn number(&mut self) -> Result<Value> {
        let start = self.pos;
        while self
            .peek()
            .is_some_and(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'+' | b'-' | b'.'))
        {
            self.pos += 1;
        }
        let token = &self.src[start..self.pos];
        let invalid = || Error::at(self.src, start, format!("invalid number `{token}`"));
        let (sign, body) = match token.as_bytes().first() {
            Some(b'+' | b'-') => (&token[..1], &token[1..]),
            _ => ("", token),
        };
        match body {
            "inf" => {
                return Ok(Value::Float(if sign == "-" {
                    f64::NEG_INFINITY
                } else {
                    f64::INFINITY
                }));
            }
            "nan" => return Ok(Value::Float(if sign == "-" { -f64::NAN } else { f64::NAN })),
            _ => {}
        }
        for (prefix, radix) in [("0x", 16), ("0o", 8), ("0b", 2)] {
            if let Some(digits) = body.strip_prefix(prefix) {
                if !sign.is_empty() || !digits_ok(digits, radix) {
                    return Err(invalid());
                }
                let clean: String = digits.chars().filter(|&c| c != '_').collect();
                return match i64::from_str_radix(&clean, radix) {
                    Ok(v) => Ok(Value::Integer(v)),
                    Err(_) => Err(Error::at(
                        self.src,
                        start,
                        format!("integer `{token}` is out of range"),
                    )),
                };
            }
        }
        // Decimal: an integer part, then a fraction and an exponent (a float has one of them)
        let int_end = body.find(['.', 'e', 'E']).unwrap_or(body.len());
        let int_part = &body[..int_end];
        if !digits_ok(int_part, 10) || (int_part.len() > 1 && int_part.starts_with('0')) {
            return Err(invalid());
        }
        let mut rest = &body[int_end..];
        let mut float = false;
        if let Some(r) = rest.strip_prefix('.') {
            let end = r.find(['e', 'E']).unwrap_or(r.len());
            if !digits_ok(&r[..end], 10) {
                return Err(invalid());
            }
            rest = &r[end..];
            float = true;
        }
        if let Some(r) = rest.strip_prefix(['e', 'E']) {
            let r = r.strip_prefix(['+', '-']).unwrap_or(r);
            if !digits_ok(r, 10) {
                return Err(invalid());
            }
            rest = "";
            float = true;
        }
        if !rest.is_empty() {
            return Err(invalid());
        }
        let clean: String = token.chars().filter(|&c| c != '_').collect();
        if float {
            let v: f64 = clean.parse().map_err(|_| invalid())?;
            if v.is_infinite() {
                return Err(Error::at(
                    self.src,
                    start,
                    format!("float `{token}` is out of range"),
                ));
            }
            Ok(Value::Float(v))
        } else {
            clean.parse::<i64>().map(Value::Integer).map_err(|_| {
                Error::at(
                    self.src,
                    start,
                    format!("integer `{token}` is out of range"),
                )
            })
        }
    }

    // ---- date-times ----

    fn digits_at(&self, at: usize, n: usize) -> bool {
        self.bytes
            .get(at..at + n)
            .is_some_and(|d| d.iter().all(u8::is_ascii_digit))
    }

    fn is_date(&self) -> bool {
        self.digits_at(self.pos, 4) && self.bytes.get(self.pos + 4) == Some(&b'-')
    }

    fn is_time(&self) -> bool {
        self.digits_at(self.pos, 2) && self.bytes.get(self.pos + 2) == Some(&b':')
    }

    /// `n` digits at the position, read.
    fn fixed(&mut self, n: usize) -> Option<u32> {
        if !self.digits_at(self.pos, n) {
            return None;
        }
        let v = self.src[self.pos..self.pos + n].parse().ok()?;
        self.pos += n;
        Some(v)
    }

    fn expect_byte(&mut self, b: u8) -> Option<()> {
        if self.peek() == Some(b) {
            self.pos += 1;
            Some(())
        } else {
            None
        }
    }

    fn datetime(&mut self) -> Result<Datetime> {
        let start = self.pos;
        let date = (|| {
            let year = self.fixed(4)?;
            self.expect_byte(b'-')?;
            let month = self.fixed(2)?;
            self.expect_byte(b'-')?;
            let day = self.fixed(2)?;
            Some((year, month, day))
        })();
        let Some((year, month, day)) = date else {
            return Err(self.error(start, "invalid date"));
        };
        let (year, month, day) = (year as u16, month as u8, day as u8);
        if !(1..=12).contains(&month) || day == 0 || day > days_in_month(year, month) {
            return Err(self.error(start, "invalid date"));
        }
        let date = Date { year, month, day };
        let has_time = match self.peek() {
            Some(b'T' | b't') => true,
            Some(b' ') => self.digits_at(self.pos + 1, 2),
            _ => false,
        };
        if !has_time {
            return Ok(Datetime {
                date: Some(date),
                time: None,
                offset: None,
            });
        }
        self.pos += 1;
        let time = self.time()?;
        let offset_at = self.pos;
        let offset = match self.peek() {
            Some(b'Z' | b'z') => {
                self.pos += 1;
                Some(0)
            }
            Some(sign @ (b'+' | b'-')) => {
                self.pos += 1;
                let parts = (|| {
                    let h = self.fixed(2)?;
                    self.expect_byte(b':')?;
                    let m = self.fixed(2)?;
                    Some((h, m))
                })();
                match parts {
                    Some((h, m)) if h < 24 && m < 60 => {
                        let minutes = (h * 60 + m) as i16;
                        Some(if sign == b'-' { -minutes } else { minutes })
                    }
                    _ => return Err(self.error(offset_at, "invalid offset")),
                }
            }
            _ => None,
        };
        Ok(Datetime {
            date: Some(date),
            time: Some(time),
            offset,
        })
    }

    fn time(&mut self) -> Result<Time> {
        let start = self.pos;
        let parts = (|| {
            let h = self.fixed(2)?;
            self.expect_byte(b':')?;
            let m = self.fixed(2)?;
            self.expect_byte(b':')?;
            let s = self.fixed(2)?;
            Some((h, m, s))
        })();
        let Some((hour, minute, second)) = parts else {
            return Err(self.error(start, "invalid time"));
        };
        if hour > 23 || minute > 59 || second > 59 {
            return Err(self.error(start, "invalid time"));
        }
        let mut nanosecond = 0u32;
        if self.peek() == Some(b'.') {
            self.pos += 1;
            let first = self.pos;
            while self.peek().is_some_and(|b| b.is_ascii_digit()) {
                let n = self.pos - first;
                if n < 9 {
                    nanosecond = nanosecond * 10 + u32::from(self.bytes[self.pos] - b'0');
                }
                self.pos += 1;
            }
            let n = self.pos - first;
            if n == 0 {
                return Err(self.error(start, "invalid time"));
            }
            for _ in n..9 {
                nanosecond *= 10;
            }
        }
        Ok(Time {
            hour: hour as u8,
            minute: minute as u8,
            second: second as u8,
            nanosecond,
        })
    }
}

/// Puts `value` under the dotted key `parts` in `t` (whose depth is `depth` and whose key from
/// the root is `names`), making the tables of the dotted key.
fn insert_dotted(
    src: &str,
    mut t: &mut Table,
    names: &mut Vec<String>,
    depth: usize,
    parts: &[KeyPart],
    value: Item,
) -> Result<()> {
    let (last, init) = parts.split_last().expect("a key has at least one part");
    if depth + init.len() > MAX_DEPTH {
        return Err(Error::at(
            src,
            last.offset,
            format!("maximum nesting depth of {MAX_DEPTH} exceeded"),
        ));
    }
    for part in init {
        names.push(part.name.clone());
        let i = match t.position(&part.name) {
            Some(i) => i,
            None => {
                let item = Item {
                    value: Value::Table(Table::new(Origin::Dotted)),
                    offset: part.offset,
                };
                t.push(part.name.clone(), part.range(), item)
            }
        };
        let shown = || shown_key(names.iter().map(String::as_str));
        let message = match &mut t.entry_mut(i).value {
            Value::Table(child) if child.origin == Origin::Dotted => None,
            // A table made as a parent of a header was not defined by it; a dotted key defines
            // it (a later header for it is then an error)
            Value::Table(child) if child.origin == Origin::Implicit => {
                child.origin = Origin::Dotted;
                None
            }
            Value::Table(child) if child.origin == Origin::Inline => Some(format!(
                "`{}` is an inline table and cannot be extended",
                shown()
            )),
            Value::Table(_)
            | Value::Array(Array {
                of_tables: true, ..
            }) => Some(format!(
                "table `{}` is already defined and cannot be extended with a dotted key",
                shown()
            )),
            _ => Some(format!("`{}` is not a table", shown())),
        };
        if let Some(message) = message {
            return Err(Error::at(src, part.offset, message));
        }
        t = match &mut t.entry_mut(i).value {
            Value::Table(child) => child,
            _ => unreachable!("checked above"),
        };
    }
    if t.position(&last.name).is_some() {
        names.push(last.name.clone());
        return Err(Error::at(
            src,
            last.offset,
            format!(
                "key `{}` is already defined",
                shown_key(names.iter().map(String::as_str))
            ),
        ));
    }
    t.push(last.name.clone(), last.range(), value);
    Ok(())
}
