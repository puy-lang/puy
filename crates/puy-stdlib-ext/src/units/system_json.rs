//! The scanning core of `System.JSON.Readers` and the escaping of `System.JSON.Writers`
//! (`docs/design/serialization.md` 8.4): the scanner reads the JSON text and hands Pascal the
//! tokens in batches, so that a token costs no call into Rust of its own; `TJsonTextReader`
//! keeps the reading API, and builds the messages and exceptions of the errors.
//!
//! The scanner checks the grammar with its own stack of the open objects and arrays (no
//! recursion, so deep nesting uses no Rust stack), checks duplicate keys and keeps the places of
//! the tokens (line, column, offset and JSON Pointer path), which Pascal asks for only when a
//! program reads them.

#[puy_ext::pascal_module(unit = "System.JSON.Native")]
pub mod native {
    use puy_ext::prelude::*;
    use std::cell::RefCell;
    use std::collections::HashSet;
    use std::rc::Rc;

    // The kinds of the tokens: the ordinals of `TJsonToken`, and `JSON_KIND_TRUE` for `true` (a
    // `Boolean` token whose text is `true`; `JSON_KIND_BOOLEAN` is `false`).
    #[pascal_const]
    pub const JSON_KIND_START_OBJECT: u8 = 1;
    #[pascal_const]
    pub const JSON_KIND_START_ARRAY: u8 = 2;
    #[pascal_const]
    pub const JSON_KIND_PROPERTY_NAME: u8 = 3;
    #[pascal_const]
    pub const JSON_KIND_INTEGER: u8 = 4;
    #[pascal_const]
    pub const JSON_KIND_FLOAT: u8 = 5;
    #[pascal_const]
    pub const JSON_KIND_STRING: u8 = 6;
    #[pascal_const]
    pub const JSON_KIND_BOOLEAN: u8 = 7;
    #[pascal_const]
    pub const JSON_KIND_NULL: u8 = 8;
    #[pascal_const]
    pub const JSON_KIND_END_OBJECT: u8 = 9;
    #[pascal_const]
    pub const JSON_KIND_END_ARRAY: u8 = 10;
    #[pascal_const]
    pub const JSON_KIND_TRUE: u8 = 11;

    // The status of a batch.
    #[pascal_const]
    pub const JSON_SCAN_MORE: u8 = 0;
    #[pascal_const]
    pub const JSON_SCAN_NEED_INPUT: u8 = 1;
    #[pascal_const]
    pub const JSON_SCAN_END: u8 = 2;
    #[pascal_const]
    pub const JSON_SCAN_FAILED: u8 = 3;

    // The errors (`TJsonTextReader` turns each into its message; docs/spec/stdlib/System.JSON/
    // Readers.md 3.4).
    #[pascal_const]
    pub const JSON_ERROR_UNEXPECTED_END: u8 = 1;
    #[pascal_const]
    pub const JSON_ERROR_UNTERMINATED_STRING: u8 = 2;
    #[pascal_const]
    pub const JSON_ERROR_DATA_AFTER_TOP: u8 = 3;
    #[pascal_const]
    pub const JSON_ERROR_UNEXPECTED_CHARACTER: u8 = 4;
    #[pascal_const]
    pub const JSON_ERROR_INVALID_LITERAL: u8 = 5;
    #[pascal_const]
    pub const JSON_ERROR_SINGLE_QUOTES: u8 = 6;
    #[pascal_const]
    pub const JSON_ERROR_COMMENT: u8 = 7;
    #[pascal_const]
    pub const JSON_ERROR_TRAILING_COMMA: u8 = 8;
    #[pascal_const]
    pub const JSON_ERROR_PROPERTY_NOT_STRING: u8 = 9;
    #[pascal_const]
    pub const JSON_ERROR_EXPECTED_COLON: u8 = 10;
    #[pascal_const]
    pub const JSON_ERROR_EXPECTED_ARRAY_DELIMITER: u8 = 11;
    #[pascal_const]
    pub const JSON_ERROR_EXPECTED_OBJECT_DELIMITER: u8 = 12;
    #[pascal_const]
    pub const JSON_ERROR_INVALID_NUMBER: u8 = 13;
    #[pascal_const]
    pub const JSON_ERROR_CONTROL_CHARACTER: u8 = 14;
    #[pascal_const]
    pub const JSON_ERROR_INVALID_ESCAPE: u8 = 15;
    #[pascal_const]
    pub const JSON_ERROR_INVALID_UNICODE_ESCAPE: u8 = 16;
    #[pascal_const]
    pub const JSON_ERROR_UNPAIRED_SURROGATE: u8 = 17;
    #[pascal_const]
    pub const JSON_ERROR_TOO_DEEP: u8 = 18;
    #[pascal_const]
    pub const JSON_ERROR_DUPLICATE_KEY: u8 = 19;
    #[pascal_const]
    pub const JSON_ERROR_INVALID_UTF8: u8 = 20;
    #[pascal_const]
    pub const JSON_ERROR_TOO_MANY_BYTES: u8 = 21;

    /// The most tokens of a batch.
    const BATCH: usize = 1024;
    /// The default limit of the depth (`MaxDepth` 0 or less).
    const DEFAULT_DEPTH: usize = 512;
    /// Objects with more keys than this find duplicates with a hash set.
    const LINEAR_KEYS: usize = 8;

    /// The tokens read by one call: their kinds, and the texts of the tokens that have one
    /// (`PropertyName`, `Integer`, `Float`, `String`), in order.
    #[pascal_record(name = "TJsonScanBatch")]
    pub struct Batch {
        pub kinds: Vec<u8>,
        pub texts: Vec<PasString>,
        /// 0 more tokens follow, 1 the scanner needs more input, 2 the input ended after the
        /// top-level value, 3 an error follows the tokens (`TJsonScanner.Error`)
        pub status: u8,
    }

    /// An error of the JSON text: its kind (the constants of `TJsonTextReader`), the code unit
    /// or the text the message names, and its place.
    #[pascal_record(name = "TJsonScanError")]
    pub struct ScanError {
        pub code: u8,
        pub code_unit: i32,
        pub text: PasString,
        pub line: i32,
        pub column: i32,
        pub offset: i64,
        pub path: PasString,
    }

    impl Batch {
        fn empty(status: u8) -> Batch {
            Batch {
                kinds: Vec::new(),
                texts: Vec::new(),
                status,
            }
        }
    }

    /// The texts of the tokens of a batch being read.
    #[derive(Default)]
    struct Texts(Vec<PasString>);

    impl Texts {
        fn push<T: Unit>(&mut self, text: &[T]) {
            self.0.push(T::text(text));
        }

        fn len(&self) -> usize {
            self.0.len()
        }

        fn truncate(&mut self, count: usize) {
            self.0.truncate(count);
        }
    }

    /// The last step of a path: none, an index or a name.
    #[derive(Clone, Debug)]
    enum Seg {
        None,
        Index(i64),
        Name(Rc<[u16]>),
    }

    #[derive(Clone, Copy, PartialEq, Eq)]
    enum Phase {
        FirstItem,
        PropertyValue,
        AfterValue,
    }

    struct Frame {
        is_object: bool,
        phase: Phase,
        /// The step from the parent to this object or array
        seg: Seg,
        /// The key whose value is read next (phase `PropertyValue`)
        property_name: Rc<[u16]>,
        next_index: i64,
        /// The keys read so far, when duplicates are errors (a hash set past `LINEAR_KEYS`)
        keys: Vec<Rc<[u16]>>,
        key_set: Option<HashSet<Rc<[u16]>>>,
    }

    /// The place of a token, kept for `Line`, `Column`, `Offset` and `Path`.
    struct TokenPlace {
        kind: u8,
        line: i32,
        column: i32,
        offset: i64,
        depth: u32,
        seg: Seg,
    }

    /// Where the scanner is in the input: the next code unit and its line, column and offset.
    #[derive(Clone, Copy)]
    struct Cursor {
        pos: usize,
        line: i32,
        column: i32,
        offset: i64,
        after_cr: bool,
    }

    /// Why a token was not read.
    enum Stop {
        /// The input so far ends inside the token: read it again with more input
        NeedInput,
        Error(ScanError),
    }

    /// The code units the scanner reads: a string as the VM holds it, or the scanner's buffer.
    trait Unit: Copy {
        fn get(self) -> u16;

        /// The string of the units `units` (the text of a token).
        fn text(units: &[Self]) -> PasString;
    }

    impl Unit for u8 {
        fn get(self) -> u16 {
            u16::from(self)
        }

        /// One-byte units come from a one-byte string, which is all ASCII: the bytes are copied
        /// as they are.
        fn text(units: &[u8]) -> PasString {
            PasString::from_ascii(units.to_vec())
                .unwrap_or_else(|bytes| PasString::from_utf16(bytes.into_iter().map(u16::from).collect()))
        }
    }

    impl Unit for u16 {
        fn get(self) -> u16 {
            self
        }

        /// One byte each when all the units are below U+0080 (`PasString::from_utf16_slice`).
        fn text(units: &[u16]) -> PasString {
            PasString::from_utf16_slice(units)
        }
    }

    /// The input of one call: the units, how many of them can be read, and what follows them.
    struct Input<'a, T> {
        units: &'a [T],
        /// Units from here on cannot be read: the end of the input, more input to come, or a
        /// decoding error (`bad`)
        limit: usize,
        eof: bool,
        bad: Option<u8>,
    }

    /// The JSON scanner of a `TJsonTextReader`. The input is a string passed again to every
    /// `ScanText` (borrowed, never copied), or the chunks of a stream (`FeedBytes`, UTF-8) or a
    /// text reader (`FeedChars`) kept in a buffer until they are read.
    #[pascal_class(name = "TJsonScanner")]
    pub struct Scanner {
        max_depth: usize,
        duplicates_error: bool,
        strict_unicode: bool,
        max_bytes: i64,
        cursor: Cursor,
        started: bool,
        // The buffer of the chunked inputs, and what is known after it
        buf: Vec<u16>,
        eof: bool,
        /// A decoding error at this index of `buf`: the units before it are read first
        bad: Option<(usize, u8)>,
        /// The bytes of a UTF-8 sequence cut by the end of a chunk
        pending: Vec<u8>,
        bytes_read: i64,
        /// Do not scan again before the buffer holds this many units past the cursor (a token
        /// longer than a chunk is scanned again only when the buffer has doubled)
        wait_for: usize,
        // The grammar
        frames: Vec<Frame>,
        root_started: bool,
        done: bool,
        err_seg: Seg,
        error: Option<ScanError>,
        // The places of the tokens of the last batch, and the path steps of the frames open
        // before it (the path of a token is found by replaying the batch from them)
        places: Vec<TokenPlace>,
        start_segs: Vec<Seg>,
        /// The last token whose path was asked for and the steps open before it, so that paths
        /// asked for in order replay each token once
        path_from: RefCell<Option<(usize, Vec<Seg>)>>,
        /// The code units of the string being read (kept between strings to save allocations)
        scratch: Vec<u16>,
    }

    fn hex_digit(c: i32) -> Option<i32> {
        match c {
            0x30..=0x39 => Some(c - 0x30),
            0x41..=0x46 => Some(c - 0x41 + 10),
            0x61..=0x66 => Some(c - 0x61 + 10),
            _ => None,
        }
    }

    fn is_word_unit(c: i32) -> bool {
        matches!(c, 0x41..=0x5A | 0x61..=0x7A | 0x30..=0x39 | 0x5F | 0x24)
    }

    fn pas_string(units: Vec<u16>) -> PasString {
        PasString::from_utf16(units)
    }

    /// The JSON Pointer text of the steps.
    fn path_text<'a>(segs: impl Iterator<Item = &'a Seg>) -> PasString {
        let mut out: Vec<u16> = Vec::new();
        for seg in segs {
            match seg {
                Seg::None => {}
                Seg::Index(i) => {
                    out.push(u16::from(b'/'));
                    out.extend(i.to_string().bytes().map(u16::from));
                }
                Seg::Name(name) => {
                    out.push(u16::from(b'/'));
                    for &u in name.iter() {
                        match u {
                            0x7E => out.extend([0x7E, u16::from(b'0')]),
                            0x2F => out.extend([0x7E, u16::from(b'1')]),
                            _ => out.push(u),
                        }
                    }
                }
            }
        }
        pas_string(out)
    }

    // The number grammar, one code unit at a time (`-?(0|[1-9][0-9]*)(\.[0-9]+)?([eE][+-]?[0-9]+)?`).
    #[derive(Clone, Copy, PartialEq, Eq)]
    enum Num {
        Start,
        Sign,
        Zero,
        Digits,
        Point,
        Fraction,
        Exponent,
        ExponentSign,
        ExponentDigits,
        Invalid,
    }

    impl Num {
        /// Accepts `c`, or returns `false` and leaves it for the next token.
        #[inline]
        fn scan(&mut self, c: i32) -> bool {
            let digit = (0x30..=0x39).contains(&c);
            let e = c == 0x65 || c == 0x45;
            *self = match *self {
                Num::Start | Num::Sign if c == 0x30 => Num::Zero,
                Num::Start | Num::Sign if digit => Num::Digits,
                Num::Start if c == 0x2D => Num::Sign,
                Num::Zero | Num::Digits if c == 0x2E => Num::Point,
                Num::Zero | Num::Digits if e => Num::Exponent,
                Num::Zero if digit || c == 0x78 || c == 0x58 => {
                    *self = Num::Invalid;
                    return false;
                }
                Num::Digits if digit => Num::Digits,
                Num::Point | Num::Fraction if digit => Num::Fraction,
                Num::Fraction if e => Num::Exponent,
                Num::Exponent | Num::ExponentSign | Num::ExponentDigits if digit => {
                    Num::ExponentDigits
                }
                Num::Exponent if c == 0x2B || c == 0x2D => Num::ExponentSign,
                _ => return false,
            };
            true
        }

        fn token(self) -> Option<u8> {
            match self {
                Num::Zero | Num::Digits => Some(JSON_KIND_INTEGER),
                Num::Fraction | Num::ExponentDigits => Some(JSON_KIND_FLOAT),
                _ => None,
            }
        }
    }

    impl Scanner {
        fn fail_at(&self, code: u8, at: Cursor) -> Stop {
            self.fail_with(code, -1, PasString::from(""), at)
        }

        fn fail_with(&self, code: u8, unit: i32, text: PasString, at: Cursor) -> Stop {
            let path = path_text(self.frames.iter().map(|f| &f.seg).chain([&self.err_seg]));
            Stop::Error(ScanError {
                code,
                code_unit: unit,
                text,
                line: at.line,
                column: at.column,
                offset: at.offset,
                path,
            })
        }

        fn fail(&self, code: u8) -> Stop {
            self.fail_at(code, self.cursor)
        }

        /// The next code unit (-1 at the end of the input) without reading it.
        #[inline]
        fn peek<T: Unit>(&self, input: &Input<'_, T>) -> Result<i32, Stop> {
            let pos = self.cursor.pos;
            if pos < input.limit {
                return Ok(i32::from(input.units[pos].get()));
            }
            if let Some(code) = input.bad {
                return Err(self.fail(code));
            }
            if input.eof {
                return Ok(-1);
            }
            Err(Stop::NeedInput)
        }

        /// Reads the code unit `c` just peeked.
        #[inline]
        fn consume(&mut self, c: i32) {
            let cur = &mut self.cursor;
            cur.pos += 1;
            cur.offset += 1;
            match c {
                13 => {
                    cur.line += 1;
                    cur.column = 1;
                }
                10 => {
                    if !cur.after_cr {
                        cur.line += 1;
                    }
                    cur.column = 1;
                }
                _ => cur.column += 1,
            }
            cur.after_cr = c == 13;
        }

        fn skip_space<T: Unit>(&mut self, input: &Input<'_, T>) -> Result<i32, Stop> {
            loop {
                let pos = self.cursor.pos;
                if pos >= input.limit {
                    // The end of the input, more input to come or a decoding error
                    return self.peek(input);
                }
                let c = i32::from(input.units[pos].get());
                if !matches!(c, 9 | 10 | 13 | 32) {
                    return Ok(c);
                }
                self.consume(c);
            }
        }

        /// Reads `n` code units that hold no line break.
        #[inline]
        fn advance_plain(&mut self, n: usize) {
            if n == 0 {
                return;
            }
            let cur = &mut self.cursor;
            cur.pos += n;
            cur.column += i32::try_from(n).unwrap_or(i32::MAX);
            cur.offset += n as i64;
            cur.after_cr = false;
        }

        /// The place of a token at the cursor, with the step and depth it has now.
        fn place(&self, kind: u8, at: Cursor) -> TokenPlace {
            TokenPlace {
                kind,
                line: at.line,
                column: at.column,
                offset: at.offset,
                depth: u32::try_from(self.frames.len()).expect("the depth is limited"),
                seg: self.err_seg.clone(),
            }
        }

        /// Reads one token: `Ok(None)` after the end of the input that follows the top-level
        /// value.
        fn read<T: Unit>(
            &mut self,
            input: &Input<'_, T>,
            texts: &mut Texts,
        ) -> Result<Option<TokenPlace>, Stop> {
            self.err_seg = Seg::None;
            if !self.frames.is_empty() {
                return self.read_in_container(input, texts).map(Some);
            }
            if !self.root_started {
                self.root_started = true;
                return self.read_value(input, texts).map(Some);
            }
            if self.skip_space(input)? >= 0 {
                return Err(self.fail(JSON_ERROR_DATA_AFTER_TOP));
            }
            Ok(None)
        }

        fn read_in_container<T: Unit>(
            &mut self,
            input: &Input<'_, T>,
            texts: &mut Texts,
        ) -> Result<TokenPlace, Stop> {
            let top = self.frames.len() - 1;
            let frame = &mut self.frames[top];
            if frame.phase == Phase::PropertyValue {
                frame.phase = Phase::AfterValue;
                self.err_seg = Seg::Name(frame.property_name.clone());
                return self.read_value(input, texts);
            }
            let is_object = frame.is_object;
            let phase = frame.phase;
            let close = if is_object { 0x7D } else { 0x5D };
            if !is_object && phase == Phase::FirstItem {
                self.err_seg = Seg::Index(frame.next_index);
            }
            let mut c = self.skip_space(input)?;
            if c == close {
                return Ok(self.pop(c));
            }
            if phase == Phase::AfterValue {
                if c < 0 {
                    return Err(self.fail(JSON_ERROR_UNEXPECTED_END));
                }
                if c == 0x2F {
                    return Err(self.fail(JSON_ERROR_COMMENT));
                }
                if c != 0x2C {
                    return Err(self.fail(if is_object {
                        JSON_ERROR_EXPECTED_OBJECT_DELIMITER
                    } else {
                        JSON_ERROR_EXPECTED_ARRAY_DELIMITER
                    }));
                }
                let comma = self.cursor;
                self.consume(c);
                if !is_object {
                    self.err_seg = Seg::Index(self.frames[top].next_index);
                }
                c = self.skip_space(input)?;
                if c == close {
                    self.err_seg = Seg::None;
                    return Err(self.fail_at(JSON_ERROR_TRAILING_COMMA, comma));
                }
            }
            if is_object {
                return self.read_property(input, texts);
            }
            let frame = &mut self.frames[top];
            frame.next_index += 1;
            frame.phase = Phase::AfterValue;
            self.read_value(input, texts)
        }

        fn pop(&mut self, c: i32) -> TokenPlace {
            let at = self.cursor;
            let frame = self.frames.pop().expect("a frame is open");
            self.err_seg = frame.seg;
            let kind = if frame.is_object { JSON_KIND_END_OBJECT } else { JSON_KIND_END_ARRAY };
            let place = self.place(kind, at);
            self.consume(c);
            place
        }

        fn read_property<T: Unit>(
            &mut self,
            input: &Input<'_, T>,
            texts: &mut Texts,
        ) -> Result<TokenPlace, Stop> {
            let c = self.peek(input)?;
            if c < 0 {
                return Err(self.fail(JSON_ERROR_UNEXPECTED_END));
            }
            if c == 0x2F {
                return Err(self.fail(JSON_ERROR_COMMENT));
            }
            if c != 0x22 {
                return Err(self.fail(JSON_ERROR_PROPERTY_NOT_STRING));
            }
            let at = self.cursor;
            self.read_string(input)?;
            let name: Rc<[u16]> = Rc::from(&self.scratch[..]);
            let c = self.skip_space(input)?;
            if c < 0 {
                return Err(self.fail(JSON_ERROR_UNEXPECTED_END));
            }
            if c == 0x2F {
                return Err(self.fail(JSON_ERROR_COMMENT));
            }
            if c != 0x3A {
                return Err(self.fail(JSON_ERROR_EXPECTED_COLON));
            }
            let top = self.frames.len() - 1;
            if self.duplicates_error && !self.add_key(top, &name) {
                let text = pas_string(name.to_vec());
                return Err(self.fail_with(JSON_ERROR_DUPLICATE_KEY, -1, text, at));
            }
            texts.push(&name[..]);
            self.err_seg = Seg::Name(name.clone());
            let frame = &mut self.frames[top];
            frame.property_name = name;
            frame.phase = Phase::PropertyValue;
            let place = self.place(JSON_KIND_PROPERTY_NAME, at);
            self.consume(c);
            Ok(place)
        }

        /// Adds a key to the object `top`, or returns `false` if it has it.
        fn add_key(&mut self, top: usize, name: &Rc<[u16]>) -> bool {
            let frame = &mut self.frames[top];
            if let Some(set) = &mut frame.key_set {
                return set.insert(name.clone());
            }
            if frame.keys.iter().any(|k| k == name) {
                return false;
            }
            frame.keys.push(name.clone());
            if frame.keys.len() > LINEAR_KEYS {
                frame.key_set = Some(frame.keys.drain(..).collect());
            }
            true
        }

        fn push(&mut self, is_object: bool) -> Result<(), Stop> {
            if self.frames.len() >= self.max_depth {
                return Err(self.fail(JSON_ERROR_TOO_DEEP));
            }
            self.frames.push(Frame {
                is_object,
                phase: Phase::FirstItem,
                seg: self.err_seg.clone(),
                property_name: Rc::from(Vec::new()),
                next_index: 0,
                keys: Vec::new(),
                key_set: None,
            });
            Ok(())
        }

        fn read_value<T: Unit>(
            &mut self,
            input: &Input<'_, T>,
            texts: &mut Texts,
        ) -> Result<TokenPlace, Stop> {
            let c = self.skip_space(input)?;
            let at = self.cursor;
            let kind = match c {
                -1 => return Err(self.fail(JSON_ERROR_UNEXPECTED_END)),
                0x22 => {
                    self.read_string(input)?;
                    texts.push(&self.scratch[..]);
                    JSON_KIND_STRING
                }
                0x27 => return Err(self.fail(JSON_ERROR_SINGLE_QUOTES)),
                0x2F => return Err(self.fail(JSON_ERROR_COMMENT)),
                0x2D | 0x30..=0x39 => {
                    let kind = self.read_number(input, at)?;
                    texts.push(&input.units[at.pos..self.cursor.pos]);
                    kind
                }
                0x41..=0x5A | 0x61..=0x7A => self.read_literal(input, at)?,
                0x5B | 0x7B => {
                    let is_object = c == 0x7B;
                    let place = self.place(if is_object { JSON_KIND_START_OBJECT } else { JSON_KIND_START_ARRAY }, at);
                    self.push(is_object)?;
                    self.consume(c);
                    return Ok(place);
                }
                _ => return Err(self.fail_with(JSON_ERROR_UNEXPECTED_CHARACTER, c, PasString::from(""), at)),
            };
            Ok(self.place(kind, at))
        }

        fn read_escape<T: Unit>(&mut self, input: &Input<'_, T>, at: Cursor) -> Result<i32, Stop> {
            let c = self.peek(input)?;
            self.consume(c);
            Ok(match c {
                0x22 | 0x2F | 0x5C => c,
                0x62 => 8,
                0x66 => 12,
                0x6E => 10,
                0x72 => 13,
                0x74 => 9,
                0x75 => {
                    let mut value = 0;
                    for _ in 0..4 {
                        let c = self.peek(input)?;
                        let Some(digit) = hex_digit(c) else {
                            return Err(self.fail_at(JSON_ERROR_INVALID_UNICODE_ESCAPE, at));
                        };
                        value = (value << 4) | digit;
                        self.consume(c);
                    }
                    value
                }
                _ => {
                    let unit = if (32..=126).contains(&c) { c } else { -1 };
                    return Err(self.fail_with(JSON_ERROR_INVALID_ESCAPE, unit, PasString::from(""), at));
                }
            })
        }

        /// Reads a string from its opening quote into `scratch`; the cursor is at the quote.
        fn read_string<T: Unit>(&mut self, input: &Input<'_, T>) -> Result<(), Stop> {
            let opening = self.cursor;
            self.consume(0x22);
            let mut out = std::mem::take(&mut self.scratch);
            out.clear();
            let result = self.read_string_into(input, opening, &mut out);
            self.scratch = out;
            result
        }

        fn read_string_into<T: Unit>(
            &mut self,
            input: &Input<'_, T>,
            opening: Cursor,
            out: &mut Vec<u16>,
        ) -> Result<(), Stop> {
            let mut high = 0;
            let mut high_escaped = false;
            let mut high_at = opening;
            loop {
                // The plain units up to a quote, a backslash, a control character or a
                // surrogate, copied at once (none of them is a line break)
                if high == 0 {
                    let start = self.cursor.pos;
                    let run = input.units[start..input.limit]
                        .iter()
                        .take_while(|u| {
                            let u = u.get();
                            u >= 0x20 && u != 0x22 && u != 0x5C && !(0xD800..=0xDFFF).contains(&u)
                        })
                        .count();
                    if run > 0 {
                        out.extend(input.units[start..start + run].iter().map(|u| u.get()));
                        let cur = &mut self.cursor;
                        cur.pos += run;
                        cur.column += i32::try_from(run).unwrap_or(i32::MAX);
                        cur.offset += run as i64;
                        cur.after_cr = false;
                    }
                }
                let at = self.cursor;
                let mut c = self.peek(input)?;
                let escaped = c == 0x5C;
                if escaped {
                    self.consume(c);
                    if self.peek(input)? < 0 {
                        return Err(self.fail_at(JSON_ERROR_UNTERMINATED_STRING, opening));
                    }
                    c = self.read_escape(input, at)?;
                }
                if high != 0 {
                    if (0xDC00..=0xDFFF).contains(&c) && escaped == high_escaped {
                        out.push(high as u16);
                        out.push(c as u16);
                        high = 0;
                        if !escaped {
                            self.consume(c);
                        }
                        continue;
                    }
                    if self.strict_unicode {
                        return Err(self.fail_with(
                            JSON_ERROR_UNPAIRED_SURROGATE,
                            high,
                            PasString::from(""),
                            high_at,
                        ));
                    }
                    out.push(0xFFFD);
                    high = 0;
                }
                if !escaped {
                    if c < 0 {
                        return Err(self.fail_at(JSON_ERROR_UNTERMINATED_STRING, opening));
                    }
                    if c == 0x22 {
                        self.consume(c);
                        return Ok(());
                    }
                    if c < 32 {
                        return Err(self.fail_with(
                            JSON_ERROR_CONTROL_CHARACTER,
                            c,
                            PasString::from(""),
                            self.cursor,
                        ));
                    }
                    self.consume(c);
                }
                if (0xD800..=0xDBFF).contains(&c) {
                    high = c;
                    high_escaped = escaped;
                    high_at = at;
                } else if (0xDC00..=0xDFFF).contains(&c) {
                    if self.strict_unicode {
                        return Err(self.fail_with(JSON_ERROR_UNPAIRED_SURROGATE, c, PasString::from(""), at));
                    }
                    out.push(0xFFFD);
                } else {
                    out.push(c as u16);
                }
            }
        }

        /// Reads a number; its text is the input from `at` to the cursor.
        fn read_number<T: Unit>(&mut self, input: &Input<'_, T>, at: Cursor) -> Result<u8, Stop> {
            let mut num = Num::Start;
            let mut i = self.cursor.pos;
            loop {
                if i >= input.limit {
                    // The unit after the number is not in the input yet (or there is none)
                    self.advance_plain(i - self.cursor.pos);
                    let c = self.peek(input)?;
                    if !num.scan(c) {
                        break;
                    }
                    i = self.cursor.pos;
                    continue;
                }
                if !num.scan(i32::from(input.units[i].get())) {
                    self.advance_plain(i - self.cursor.pos);
                    break;
                }
                i += 1;
            }
            num.token().ok_or_else(|| self.fail_at(JSON_ERROR_INVALID_NUMBER, at))
        }

        fn read_literal<T: Unit>(&mut self, input: &Input<'_, T>, at: Cursor) -> Result<u8, Stop> {
            let mut c = self.peek(input)?;
            while is_word_unit(c) {
                self.consume(c);
                c = self.peek(input)?;
            }
            let word: Vec<u16> = input.units[at.pos..self.cursor.pos].iter().map(|u| u.get()).collect();
            let is = |s: &str| word.iter().copied().eq(s.bytes().map(u16::from));
            if is("true") {
                return Ok(JSON_KIND_TRUE);
            }
            if is("false") {
                return Ok(JSON_KIND_BOOLEAN);
            }
            if is("null") {
                return Ok(JSON_KIND_NULL);
            }
            let prefix_of = |s: &str| {
                word.len() <= s.len() && word.iter().copied().eq(s.bytes().take(word.len()).map(u16::from))
            };
            if c < 0 && (prefix_of("true") || prefix_of("false") || prefix_of("null")) {
                return Err(self.fail(JSON_ERROR_UNEXPECTED_END));
            }
            Err(self.fail_with(JSON_ERROR_INVALID_LITERAL, -1, pas_string(word), at))
        }

        /// Reads tokens from `input` until the batch is full, the input runs out or the
        /// reading ends.
        fn run<T: Unit>(&mut self, input: &Input<'_, T>) -> Batch {
            self.places.clear();
            self.path_from.replace(None);
            self.start_segs.clear();
            self.start_segs.extend(self.frames.iter().map(|f| f.seg.clone()));
            let mut kinds = Vec::new();
            let mut texts = Texts::default();
            if self.error.is_some() {
                return Batch::empty(JSON_SCAN_FAILED);
            }
            if self.done {
                return Batch::empty(JSON_SCAN_END);
            }
            if !self.started {
                // A byte order mark is skipped once and not counted in the places
                let pos = self.cursor.pos;
                if pos < input.limit {
                    self.started = true;
                    if input.units[pos].get() == 0xFEFF {
                        self.cursor.pos += 1;
                    }
                } else if input.eof || input.bad.is_some() {
                    self.started = true;
                }
            }
            let status = loop {
                if kinds.len() == BATCH {
                    break JSON_SCAN_MORE;
                }
                let saved = self.cursor;
                let saved_root = self.root_started;
                let saved_top = self.frames.last().map(|f| (f.phase, f.next_index));
                let text_count = texts.len();
                match self.read(input, &mut texts) {
                    Ok(Some(place)) => {
                        kinds.push(place.kind);
                        self.places.push(place);
                    }
                    Ok(None) => {
                        self.done = true;
                        break JSON_SCAN_END;
                    }
                    Err(Stop::NeedInput) => {
                        // Nothing of the cut token is kept: it is read again from its start
                        self.cursor = saved;
                        self.root_started = saved_root;
                        if let (Some(f), Some((phase, next_index))) =
                            (self.frames.last_mut(), saved_top)
                        {
                            f.phase = phase;
                            f.next_index = next_index;
                        }
                        texts.truncate(text_count);
                        if kinds.is_empty() {
                            self.wait_for = (input.limit - saved.pos).saturating_mul(2);
                        }
                        break JSON_SCAN_NEED_INPUT;
                    }
                    Err(Stop::Error(e)) => {
                        self.error = Some(e);
                        break JSON_SCAN_FAILED;
                    }
                }
            };
            Batch {
                kinds,
                texts: texts.0,
                status,
            }
        }

        /// Scans the buffer of the chunked inputs.
        fn run_buffer(&mut self) -> Batch {
            let pos = self.cursor.pos;
            if !self.eof
                && self.bad.is_none()
                && self.buf.len() - pos < self.wait_for
                && self.error.is_none()
                && !self.done
            {
                self.places.clear();
                self.path_from.replace(None);
                self.start_segs.clear();
                self.start_segs.extend(self.frames.iter().map(|f| f.seg.clone()));
                return Batch::empty(JSON_SCAN_NEED_INPUT);
            }
            self.wait_for = 0;
            // Drop the units already read
            if pos >= 4096 && pos * 2 >= self.buf.len() {
                self.buf.drain(..pos);
                self.cursor.pos = 0;
                if let Some((at, _)) = &mut self.bad {
                    *at -= pos;
                }
            }
            let buf = std::mem::take(&mut self.buf);
            let (limit, bad) = match self.bad {
                Some((at, code)) => (at, Some(code)),
                None => (buf.len(), None),
            };
            let input = Input { units: &buf[..], limit, eof: self.eof && bad.is_none(), bad };
            let batch = self.run(&input);
            self.buf = buf;
            batch
        }

        /// Marks a decoding error at the end of the buffer.
        fn mark_bad(&mut self, code: u8) {
            self.bad = Some((self.buf.len(), code));
            self.pending.clear();
        }
    }

    #[pascal_methods]
    impl Scanner {
        /// A scanner with the limits of `TJSONParseOptions` (`MaxDepth` 0 or less: 512;
        /// `MaxBytes` 0 or less: none, and only for `FeedBytes`).
        #[pascal_constructor]
        pub fn new(max_depth: i32, duplicates_error: bool, strict_unicode: bool, max_bytes: i64) -> Self {
            Scanner {
                max_depth: usize::try_from(max_depth)
                    .ok()
                    .filter(|&d| d > 0)
                    .unwrap_or(DEFAULT_DEPTH),
                duplicates_error,
                strict_unicode,
                max_bytes,
                cursor: Cursor { pos: 0, line: 1, column: 1, offset: 0, after_cr: false },
                started: false,
                buf: Vec::new(),
                eof: false,
                bad: None,
                pending: Vec::new(),
                bytes_read: 0,
                wait_for: 0,
                frames: Vec::new(),
                root_started: false,
                done: false,
                err_seg: Seg::None,
                error: None,
                places: Vec::new(),
                start_segs: Vec::new(),
                path_from: RefCell::new(None),
                scratch: Vec::new(),
            }
        }

        /// The next tokens of the string `source`, which must be the same string on every call.
        pub fn scan_text(&mut self, source: PasStr<'_>) -> Batch {
            match source {
                PasStr::Ascii(units) => {
                    self.run(&Input { units, limit: units.len(), eof: true, bad: None })
                }
                PasStr::Utf16(units) => {
                    self.run(&Input { units, limit: units.len(), eof: true, bad: None })
                }
            }
        }

        /// The next tokens of the chunks fed so far.
        pub fn scan(&mut self) -> Batch {
            self.run_buffer()
        }

        /// Adds the first `count` code units of `chars` (from a text reader); `count` 0 is the
        /// end of the input.
        pub fn feed_chars(&mut self, chars: &[PasChar], count: i32) {
            let count = usize::try_from(count).unwrap_or(0).min(chars.len());
            if count == 0 {
                self.eof = true;
                return;
            }
            self.buf.extend(chars[..count].iter().map(|c| c.0));
        }

        /// Adds the first `count` bytes of `bytes` (UTF-8, from a stream); `count` 0 is the end
        /// of the input.
        pub fn feed_bytes(&mut self, bytes: &[u8], count: i32) {
            let count = usize::try_from(count).unwrap_or(0).min(bytes.len());
            if self.bad.is_some() {
                return;
            }
            let last = count == 0;
            let mut data = std::mem::take(&mut self.pending);
            data.extend_from_slice(&bytes[..count]);
            let limit = self.max_bytes;
            let mut i = 0;
            while i < data.len() {
                let lead = data[i];
                if lead < 0x80 && (limit <= 0 || self.bytes_read < limit) {
                    // A run of ASCII bytes
                    let mut end = i;
                    while end < data.len() && data[end] < 0x80 {
                        end += 1;
                    }
                    if limit > 0 {
                        let room = usize::try_from(limit - self.bytes_read).unwrap_or(usize::MAX);
                        end = end.min(i + room);
                    }
                    self.buf.extend(data[i..end].iter().map(|&b| u16::from(b)));
                    self.bytes_read += (end - i) as i64;
                    i = end;
                    continue;
                }
                // One scalar value: its bytes are counted against the limit one at a time, as
                // they are read
                let (needed, mut code_point, minimum) = match lead {
                    0x00..=0x7F => (0, u32::from(lead), 0),
                    0xC2..=0xDF => (1, u32::from(lead & 0x1F), 0x80),
                    0xE0..=0xEF => (2, u32::from(lead & 0x0F), 0x800),
                    0xF0..=0xF4 => (3, u32::from(lead & 0x07), 0x10000),
                    _ => (usize::MAX, 0, 0),
                };
                let mut read = self.bytes_read;
                let over = |read: i64| limit > 0 && read == limit;
                if over(read) {
                    self.mark_bad(JSON_ERROR_TOO_MANY_BYTES);
                    return;
                }
                read += 1;
                if needed == usize::MAX {
                    self.mark_bad(JSON_ERROR_INVALID_UTF8);
                    return;
                }
                let mut j = i + 1;
                let mut cut = false;
                for _ in 0..needed {
                    if j == data.len() {
                        cut = true;
                        break;
                    }
                    if over(read) {
                        self.mark_bad(JSON_ERROR_TOO_MANY_BYTES);
                        return;
                    }
                    read += 1;
                    let next = data[j];
                    if !(0x80..=0xBF).contains(&next) {
                        self.mark_bad(JSON_ERROR_INVALID_UTF8);
                        return;
                    }
                    code_point = (code_point << 6) | u32::from(next & 0x3F);
                    j += 1;
                }
                if cut {
                    if last {
                        // The input ends inside the sequence
                        self.mark_bad(JSON_ERROR_INVALID_UTF8);
                        return;
                    }
                    self.pending = data[i..].to_vec();
                    return;
                }
                if code_point < minimum
                    || code_point > 0x10FFFF
                    || (0xD800..=0xDFFF).contains(&code_point)
                {
                    self.mark_bad(JSON_ERROR_INVALID_UTF8);
                    return;
                }
                if code_point < 0x10000 {
                    self.buf.push(code_point as u16);
                } else {
                    let v = code_point - 0x10000;
                    self.buf.push(0xD800 + (v >> 10) as u16);
                    self.buf.push(0xDC00 + (v & 0x3FF) as u16);
                }
                self.bytes_read = read;
                i = j;
            }
            if last {
                self.eof = true;
            }
        }

        /// The error that ended the reading (status 3).
        pub fn error(&self) -> ScanError {
            self.error.as_ref().map_or_else(
                || ScanError {
                    code: 0,
                    code_unit: -1,
                    text: PasString::from(""),
                    line: 0,
                    column: 0,
                    offset: 0,
                    path: PasString::from(""),
                },
                |e| ScanError {
                    code: e.code,
                    code_unit: e.code_unit,
                    text: e.text.clone(),
                    line: e.line,
                    column: e.column,
                    offset: e.offset,
                    path: e.path.clone(),
                },
            )
        }

        /// The line of the token `index` of the last batch.
        pub fn token_line(&self, index: i32) -> i32 {
            self.token(index).map_or(self.cursor.line, |p| p.line)
        }

        pub fn token_column(&self, index: i32) -> i32 {
            self.token(index).map_or(self.cursor.column, |p| p.column)
        }

        pub fn token_offset(&self, index: i32) -> i64 {
            self.token(index).map_or(self.cursor.offset, |p| p.offset)
        }

        /// The path (JSON Pointer) of the token `index` of the last batch.
        pub fn token_path(&self, index: i32) -> PasString {
            let Some(i) = usize::try_from(index).ok().filter(|&i| i < self.places.len()) else {
                return PasString::from("");
            };
            let mut cache = self.path_from.borrow_mut();
            let (from, mut segs) = match cache.take() {
                Some((at, segs)) if at <= i => (at, segs),
                _ => (0, self.start_segs.clone()),
            };
            for p in &self.places[from..i] {
                match p.kind {
                    JSON_KIND_START_OBJECT | JSON_KIND_START_ARRAY => segs.push(p.seg.clone()),
                    JSON_KIND_END_OBJECT | JSON_KIND_END_ARRAY => {
                        segs.pop();
                    }
                    _ => {}
                }
            }
            let place = &self.places[i];
            let text = path_text(segs[..place.depth as usize].iter().chain([&place.seg]));
            *cache = Some((i, segs));
            text
        }

        /// The place of the next code unit to read: line, column and offset.
        pub fn line(&self) -> i32 {
            self.cursor.line
        }

        pub fn column(&self) -> i32 {
            self.cursor.column
        }

        pub fn offset(&self) -> i64 {
            self.cursor.offset
        }
    }

    impl Scanner {
        fn token(&self, index: i32) -> Option<&TokenPlace> {
            usize::try_from(index).ok().and_then(|i| self.places.get(i))
        }
    }

    /// The JSON string of `s` with its quotes (docs/spec/stdlib/System.JSON/Readers.md 5):
    /// `"`, `\` and the control characters escaped (`\b`, `\t`, `\n`, `\f`, `\r`, the others
    /// `\u00XX`), a lone surrogate written as U+FFFD, and with `escape_non_ascii` every unit from
    /// U+007F on as `\uXXXX` (a pair as two escapes). With `comma` a `,` goes before it and with
    /// `colon` a `:` after it (a key of `TJsonTextWriter`, written in one piece).
    #[pascal_function]
    pub fn json_quote(s: PasStr<'_>, escape_non_ascii: bool, comma: bool, colon: bool) -> PasString {
        match s {
            PasStr::Ascii(bytes) => {
                let plain = !bytes.iter().any(|&b| {
                    b < 0x20 || b == b'"' || b == b'\\' || (escape_non_ascii && b == 0x7F)
                });
                if plain {
                    let mut out = String::with_capacity(bytes.len() + 4);
                    if comma {
                        out.push(',');
                    }
                    out.push('"');
                    // Copied as a whole: pushed character by character, it was most of the call
                    out.push_str(std::str::from_utf8(bytes).expect("a one-byte string is ASCII"));
                    out.push('"');
                    if colon {
                        out.push(':');
                    }
                    return PasString::from(out);
                }
                quote_units(bytes, escape_non_ascii, comma, colon)
            }
            PasStr::Utf16(units) => quote_units(units, escape_non_ascii, comma, colon),
        }
    }

    fn push_hex(out: &mut Vec<u16>, unit: u16) {
        const HEX: &[u8; 16] = b"0123456789abcdef";
        out.extend([u16::from(b'\\'), u16::from(b'u')]);
        for shift in [12, 8, 4, 0] {
            out.push(u16::from(HEX[usize::from((unit >> shift) & 0xF)]));
        }
    }

    fn quote_units<T: Unit>(units: &[T], escape_non_ascii: bool, comma: bool, colon: bool) -> PasString {
        let mut out: Vec<u16> = Vec::with_capacity(units.len() + 4);
        if comma {
            out.push(u16::from(b','));
        }
        out.push(u16::from(b'"'));
        let mut i = 0;
        while i < units.len() {
            let c = units[i].get();
            i += 1;
            let short = match c {
                0x22 => Some(b'"'),
                0x5C => Some(b'\\'),
                8 => Some(b'b'),
                9 => Some(b't'),
                10 => Some(b'n'),
                12 => Some(b'f'),
                13 => Some(b'r'),
                _ => None,
            };
            if let Some(e) = short {
                out.extend([u16::from(b'\\'), u16::from(e)]);
                continue;
            }
            if (0xD800..=0xDBFF).contains(&c) && i < units.len() {
                let low = units[i].get();
                if (0xDC00..=0xDFFF).contains(&low) {
                    i += 1;
                    if escape_non_ascii {
                        push_hex(&mut out, c);
                        push_hex(&mut out, low);
                    } else {
                        out.extend([c, low]);
                    }
                    continue;
                }
            }
            if (0xD800..=0xDFFF).contains(&c) {
                if escape_non_ascii {
                    push_hex(&mut out, 0xFFFD);
                } else {
                    out.push(0xFFFD);
                }
                continue;
            }
            if c < 32 || (escape_non_ascii && c >= 0x7F) {
                push_hex(&mut out, c);
                continue;
            }
            out.push(c);
        }
        out.push(u16::from(b'"'));
        if colon {
            out.push(u16::from(b':'));
        }
        pas_string(out)
    }
}
