//! The parsing of HTTP/1.1 message heads and chunk size lines for the Pascal unit `Puy.Net.Http`
//! (docs/design/http.md 3). `THttpReader` keeps the I/O, the buffer, the headers object and the
//! exceptions; these functions read the bytes it has buffered and say how far they got.
//!
//! The functions read the lines in order and stop at the first line that breaks a rule, so a
//! malformed line is reported as soon as it is complete, whether or not the rest of the head has
//! arrived. When the bytes run out first, the result asks for more and says how far the parse
//! got (`THttpResume`): the reader reads more and calls again with the same start and that
//! state, and the parse goes on from the line it stopped in, without reading the checked bytes
//! again. Only the call that reaches the end makes the text, in one more pass from the start.
//!
//! The parts of the head (the method, the target or the reason phrase, and the name and the
//! value of each header line) come back as one string, the parts one after another, and the
//! length of each in the order they came: Pascal cuts the strings out of it with `Copy`. The VM
//! copies a value of a result one element at a time, at about the same cost for a string as for
//! an integer, but takes a `Vec<u8>` as it is: one string and the lengths written as bytes are
//! given back in place of a string for every part.

#[puy_ext::pascal_module(unit = "Puy.Net.Http.Native")]
pub mod native {
    use puy_ext::{PasError, PasString};

    /// The parse reached the end of the head (or of the chunk size line and the trailers)
    const DONE: u8 = 0;
    /// The bytes ran out first; `error` is the error if the input ends here
    const MORE: u8 = 1;
    /// A line broke a rule; `error` is its kind
    const MALFORMED: u8 = 2;

    // The kinds of errors; Puy.Net.Http writes the messages and picks the status codes
    const START_LINE_TOO_LONG: u8 = 1;
    const HEADER_LINE_TOO_LONG: u8 = 2;
    const HEAD_TOO_LARGE: u8 = 3;
    const TOO_MANY_HEADERS: u8 = 4;
    const BAD_LINE_ENDING: u8 = 5;
    const OBSOLETE_FOLDING: u8 = 6;
    const MALFORMED_HEADER: u8 = 7;
    /// `detail` is the name of the header
    const HEADER_CONTROL: u8 = 8;
    const BAD_REQUEST_LINE: u8 = 9;
    const BAD_STATUS_LINE: u8 = 10;
    /// `detail` is the version
    const UNSUPPORTED_VERSION: u8 = 11;
    const BROKEN_HEAD: u8 = 12;
    const CHUNK_LINE_TOO_LONG: u8 = 13;
    /// `detail` is the size as written
    const BAD_CHUNK_SIZE: u8 = 14;
    /// `detail` is the size as written
    const CHUNK_SIZE_TOO_LARGE: u8 = 15;
    const BROKEN_CHUNK: u8 = 16;
    const BAD_CHUNK_ENDING: u8 = 17;

    /// How far a parse that ran out of bytes got, for the next call to go on from there
    #[pascal_record(name = "THttpResume")]
    pub struct Resume {
        /// 0 in the start line (or the chunk size line), 1 in the header lines (or trailers)
        pub phase: u8,
        /// Where the line the parse stopped in starts, from the start of the bytes; in phase 1,
        /// the lines before it are checked
        pub line: i32,
        /// How far the bytes from `line` are known to hold no CR and no LF
        pub scan: i32,
        /// Phase 1: the header lines before `line`, and the bytes of the head before it
        pub count: i32,
        pub total: i64,
    }

    #[pascal_record(name = "THttpParsed")]
    pub struct Parsed {
        /// 0 done, 1 more bytes needed, 2 malformed
        pub state: u8,
        /// The kind of the error (see the constants), or 0
        pub error: u8,
        /// The text the message of the error quotes, or ''
        pub detail: PasString,
        /// Done: the bytes of the head, or of the chunk line with its trailers, from the start
        pub consumed: i32,
        /// 0 HTTP/1.0, 1 HTTP/1.1 (`THttpVersion`)
        pub version: u8,
        /// A response's status code
        pub status_code: i32,
        /// The size of the chunk
        pub chunk_size: i64,
        /// The parts of a head one after another, each read as UTF-8 with an invalid sequence
        /// as U+FFFD: a request's method and target, or a response's reason phrase, then the
        /// name and the value of each header line in the order they came (the value without the
        /// whitespace around it). A chunk's trailers are not kept.
        pub text: PasString,
        /// The length of each part of `text` in characters (UTF-16 code units), in its order:
        /// a length below 255 as one byte, any other as the byte 255 and the four bytes of the
        /// length, least significant first
        pub spans: Vec<u8>,
        /// How many of them are named `Content-Length`, `Transfer-Encoding` and `Host` (ASCII
        /// case ignored), so that the reader looks them up only when they are there
        pub content_lengths: i32,
        pub transfer_encodings: i32,
        pub hosts: i32,
        /// More bytes needed: the state to pass to the next call
        pub resume: Resume,
    }

    /// The limits of `THttpLimits` that apply to a head or to trailers
    #[derive(Clone, Copy)]
    struct Limits {
        start_line: usize,
        header_line: usize,
        header_bytes: i64,
        header_count: usize,
    }

    impl Limits {
        fn new(start_line: i32, header_line: i32, header_bytes: i32, header_count: i32) -> Limits {
            // THttpReader.Create checks that every limit is 1 or more
            let size = |n: i32| usize::try_from(n).unwrap_or(0);
            Limits {
                start_line: size(start_line),
                header_line: size(header_line),
                header_bytes: i64::from(header_bytes),
                header_count: size(header_count),
            }
        }
    }

    /// Why a parse stopped before the end
    enum Stop {
        /// The bytes ran out; the error if the input ends here
        More(u8),
        /// The error and the text its message quotes
        Malformed(u8, Vec<u8>),
    }

    /// [`Resume`] in the sizes of Rust
    #[derive(Clone, Copy, Default)]
    struct Progress {
        lines: bool,
        line: usize,
        scan: usize,
        count: usize,
        total: i64,
    }

    impl Progress {
        fn from_record(r: &Resume, len: usize) -> Progress {
            // A resume state comes from an earlier call on the same bytes; clamp it all the same
            let at = |n: i32| usize::try_from(n).unwrap_or(0).min(len);
            Progress {
                lines: r.phase == 1,
                line: at(r.line),
                scan: at(r.scan),
                count: usize::try_from(r.count).unwrap_or(0),
                total: r.total,
            }
        }

        fn record(self) -> Resume {
            // Offsets in the buffer of THttpReader, an array of Pascal shorter than 2 GiB
            let int = |n: usize| i32::try_from(n).expect("a Pascal array is shorter than 2 GiB");
            Resume {
                phase: u8::from(self.lines),
                line: int(self.line),
                scan: int(self.scan),
                count: int(self.count),
                total: self.total,
            }
        }
    }

    fn malformed<T>(kind: u8) -> Result<T, Stop> {
        Err(Stop::Malformed(kind, Vec::new()))
    }

    fn blank() -> PasString {
        PasString::from(String::new())
    }

    fn empty() -> Parsed {
        Parsed {
            state: DONE,
            error: 0,
            detail: blank(),
            consumed: 0,
            version: 0,
            status_code: 0,
            chunk_size: 0,
            text: blank(),
            spans: Vec::new(),
            content_lengths: 0,
            transfer_encodings: 0,
            hosts: 0,
            resume: Progress::default().record(),
        }
    }

    fn text(bytes: &[u8]) -> PasString {
        match std::str::from_utf8(bytes) {
            Ok(s) => PasString::from(s),
            Err(_) => PasString::from(String::from_utf8_lossy(bytes).into_owned()),
        }
    }

    /// The parts of a head as they are read, for `Parsed::text` and `Parsed::spans`
    #[derive(Default)]
    struct Parts {
        text: String,
        spans: Vec<u8>,
    }

    impl Parts {
        fn push(&mut self, bytes: &[u8]) {
            let len = match std::str::from_utf8(bytes) {
                Ok(s) => {
                    self.text.push_str(s);
                    if s.is_ascii() { s.len() } else { s.encode_utf16().count() }
                }
                // The parts are cut at ASCII bytes, so reading each on its own reads the bytes
                // as reading the whole head would
                Err(_) => {
                    let part = String::from_utf8_lossy(bytes);
                    self.text.push_str(&part);
                    part.encode_utf16().count()
                }
            };
            match u8::try_from(len) {
                Ok(n) if n < 255 => self.spans.push(n),
                _ => {
                    // A part is shorter than a line, whose length is at most a limit of i32
                    let n = u32::try_from(len).expect("a part is shorter than a line");
                    self.spans.push(255);
                    self.spans.extend_from_slice(&n.to_le_bytes());
                }
            }
        }

        fn store(self, parsed: &mut Parsed) {
            parsed.text = PasString::from(self.text);
            parsed.spans = self.spans;
        }
    }

    fn finish(result: Result<Parsed, Stop>) -> Parsed {
        match result {
            Ok(parsed) => parsed,
            Err(Stop::More(error)) => Parsed { state: MORE, error, ..empty() },
            Err(Stop::Malformed(error, detail)) => {
                Parsed { state: MALFORMED, error, detail: text(&detail), ..empty() }
            }
        }
    }

    struct Cursor<'a> {
        bytes: &'a [u8],
        pos: usize,
        /// The state of the earlier call: the line at `hint.line` is known to hold no CR and no
        /// LF up to `hint.scan`
        hint: Progress,
        /// Where the parse is, for the next call if the bytes run out
        progress: Progress,
    }

    impl<'a> Cursor<'a> {
        fn new(bytes: &'a [u8], hint: Progress) -> Cursor<'a> {
            Cursor { bytes, pos: 0, hint, progress: Progress::default() }
        }

        /// The next line without its CRLF. A line longer than `limit` bytes is `too_long`, a CR
        /// or LF that is not part of a CRLF is malformed, and the end of the bytes asks for more
        /// with `eof` as the error if the input ends there. The checks come in the order of the
        /// bytes, as a reader that reads one byte at a time would make them.
        fn line(&mut self, limit: usize, too_long: u8, eof: u8) -> Result<&'a [u8], Stop> {
            let rest = &self.bytes[self.pos..];
            // At most limit bytes and the byte after them can be looked at before deciding
            let window = &rest[..rest.len().min(limit.saturating_add(1))];
            // The bytes an earlier call scanned in this line hold no CR and no LF
            let skip = if self.hint.line == self.pos { self.hint.scan.saturating_sub(self.pos) } else { 0 };
            let skip = skip.min(window.len());
            self.progress.line = self.pos;
            let found = window[skip..].iter().position(|&b| b == b'\r' || b == b'\n');
            let Some(at) = found.map(|at| at + skip) else {
                if window.len() > limit {
                    return malformed(too_long);
                }
                self.progress.scan = self.pos + window.len();
                return Err(Stop::More(eof));
            };
            if window[at] == b'\n' {
                return malformed(BAD_LINE_ENDING);
            }
            match rest.get(at + 1) {
                None => {
                    self.progress.scan = self.pos + at;
                    Err(Stop::More(eof))
                }
                Some(b'\n') => {
                    self.pos += at + 2;
                    Ok(&rest[..at])
                }
                Some(_) => malformed(BAD_LINE_ENDING),
            }
        }
    }

    /// The signs a token may hold besides letters and digits (RFC 9110 5.6.2)
    const TOKEN_SIGNS: &[u8] = b"!#$%&'*+-.^_`|~";

    /// The bytes of a token
    const TOKEN: [bool; 256] = {
        let mut table = [false; 256];
        let mut b = 0;
        while b < 256 {
            table[b] = (b as u8).is_ascii_alphanumeric();
            b += 1;
        }
        let mut i = 0;
        while i < TOKEN_SIGNS.len() {
            table[TOKEN_SIGNS[i] as usize] = true;
            i += 1;
        }
        table
    };

    fn is_token(bytes: &[u8]) -> bool {
        !bytes.is_empty() && bytes.iter().all(|&b| TOKEN[usize::from(b)])
    }

    fn is_target(bytes: &[u8]) -> bool {
        !bytes.is_empty() && bytes.iter().all(|&b| (0x21..=0x7e).contains(&b))
    }

    /// A control character other than a tab. Bytes of 0x80 and more are UTF-8 sequences (or
    /// U+FFFD), never a control character.
    fn has_control(bytes: &[u8]) -> bool {
        bytes.iter().any(|&b| (b < 0x20 && b != b'\t') || b == 0x7f)
    }

    fn trim_ows(mut bytes: &[u8]) -> &[u8] {
        while let [b' ' | b'\t', rest @ ..] = bytes {
            bytes = rest;
        }
        while let [rest @ .., b' ' | b'\t'] = bytes {
            bytes = rest;
        }
        bytes
    }

    fn version(bytes: &[u8], bad_line: u8) -> Result<u8, Stop> {
        match bytes {
            b"HTTP/1.1" => Ok(1),
            b"HTTP/1.0" => Ok(0),
            [b'H', b'T', b'T', b'P', b'/', major, b'.', minor]
                if major.is_ascii_digit() && minor.is_ascii_digit() && bytes != b"HTTP/0.9" =>
            {
                Err(Stop::Malformed(UNSUPPORTED_VERSION, bytes.to_vec()))
            }
            _ => malformed(bad_line),
        }
    }

    fn request_line(line: &[u8], parsed: &mut Parsed, parts: &mut Parts) -> Result<(), Stop> {
        let first = line.iter().position(|&b| b == b' ');
        let second = first.and_then(|f| line[f + 1..].iter().position(|&b| b == b' ').map(|s| f + 1 + s));
        let (Some(first), Some(second)) = (first, second) else {
            return malformed(BAD_REQUEST_LINE);
        };
        let method = &line[..first];
        let target = &line[first + 1..second];
        if method.is_empty() || target.is_empty() || !is_token(method) || !is_target(target) {
            return malformed(BAD_REQUEST_LINE);
        }
        parsed.version = version(&line[second + 1..], BAD_REQUEST_LINE)?;
        parts.push(method);
        parts.push(target);
        Ok(())
    }

    fn status_line(line: &[u8], parsed: &mut Parsed, parts: &mut Parts) -> Result<(), Stop> {
        let Some(space) = line.iter().position(|&b| b == b' ') else {
            return malformed(BAD_STATUS_LINE);
        };
        let code = match line.get(space + 1..space + 4) {
            Some(&[a, b, c]) if [a, b, c].iter().all(u8::is_ascii_digit) => {
                i32::from(a - b'0') * 100 + i32::from(b - b'0') * 10 + i32::from(c - b'0')
            }
            _ => return malformed(BAD_STATUS_LINE),
        };
        if !(100..=599).contains(&code) {
            return malformed(BAD_STATUS_LINE);
        }
        let mut reason: &[u8] = &[];
        if line.len() > space + 4 {
            if line[space + 4] != b' ' {
                return malformed(BAD_STATUS_LINE);
            }
            reason = &line[space + 5..];
            if has_control(reason) {
                return malformed(BAD_STATUS_LINE);
            }
        }
        parsed.version = version(&line[..space], BAD_STATUS_LINE)?;
        parsed.status_code = code;
        parts.push(reason);
        Ok(())
    }

    /// Header lines up to the empty line, after `count` lines and `total` bytes before them.
    /// `keep` is `None` for trailers, which are checked and dropped, and for a check that keeps
    /// nothing.
    fn header_lines(
        c: &mut Cursor<'_>,
        limits: Limits,
        mut total: i64,
        mut count: usize,
        eof: u8,
        mut keep: Option<(&mut Parsed, &mut Parts)>,
    ) -> Result<(), Stop> {
        if total > limits.header_bytes {
            return malformed(HEAD_TOO_LARGE);
        }
        loop {
            c.progress = Progress { lines: true, line: c.pos, scan: c.pos, count, total };
            let line = c.line(limits.header_line, HEADER_LINE_TOO_LONG, eof)?;
            // A line is at most a limit of i32 long, so the sum cannot overflow
            total += line.len() as i64 + 2;
            if total > limits.header_bytes {
                return malformed(HEAD_TOO_LARGE);
            }
            if line.is_empty() {
                return Ok(());
            }
            if count == limits.header_count {
                return malformed(TOO_MANY_HEADERS);
            }
            count += 1;
            if line[0] == b' ' || line[0] == b'\t' {
                return malformed(OBSOLETE_FOLDING);
            }
            let colon = line.iter().position(|&b| b == b':').unwrap_or(0);
            let name = &line[..colon];
            if colon == 0 || !is_token(name) {
                return malformed(MALFORMED_HEADER);
            }
            let value = trim_ows(&line[colon + 1..]);
            if has_control(value) {
                return Err(Stop::Malformed(HEADER_CONTROL, name.to_vec()));
            }
            if let Some((parsed, parts)) = keep.as_mut() {
                if name.eq_ignore_ascii_case(b"Content-Length") {
                    parsed.content_lengths += 1;
                } else if name.eq_ignore_ascii_case(b"Transfer-Encoding") {
                    parsed.transfer_encodings += 1;
                } else if name.eq_ignore_ascii_case(b"Host") {
                    parsed.hosts += 1;
                }
                parts.push(name);
                parts.push(value);
            }
        }
    }

    fn head(c: &mut Cursor<'_>, request: bool, limits: Limits) -> Result<Parsed, Stop> {
        if c.hint.lines {
            // The start line and the lines before hint.line are checked: check the rest, and
            // make the strings in one pass from the start once the head is complete
            let hint = c.hint;
            c.pos = hint.line;
            header_lines(c, limits, hint.total, hint.count, BROKEN_HEAD, None)?;
            let mut whole = Cursor::new(c.bytes, Progress::default());
            let parsed = head(&mut whole, request, limits)?;
            c.pos = whole.pos;
            return Ok(parsed);
        }
        let too_long = START_LINE_TOO_LONG;
        let mut line = c.line(limits.start_line, too_long, BROKEN_HEAD)?;
        // A server skips one empty line before the request line (RFC 9112 2.2)
        if request && line.is_empty() {
            line = c.line(limits.start_line, too_long, BROKEN_HEAD)?;
        }
        let mut parsed = empty();
        let mut parts = Parts::default();
        if request {
            request_line(line, &mut parsed, &mut parts)?;
        } else {
            status_line(line, &mut parsed, &mut parts)?;
        }
        // Room for a typical head (about 16 lines, 1 KiB); the bytes buffered may hold much more
        parts.text.reserve(1024);
        parts.spans.reserve(34);
        let total = line.len() as i64 + 2;
        header_lines(c, limits, total, 0, BROKEN_HEAD, Some((&mut parsed, &mut parts)))?;
        parts.store(&mut parsed);
        Ok(parsed)
    }

    fn chunk_size(line: &[u8]) -> Result<i64, Stop> {
        let size = &line[..line.iter().position(|&b| b == b';').unwrap_or(line.len())];
        if size.is_empty() || !size.iter().all(u8::is_ascii_hexdigit) {
            return Err(Stop::Malformed(BAD_CHUNK_SIZE, size.to_vec()));
        }
        let mut n: i64 = 0;
        for &b in size {
            let digit = i64::from(char::from(b).to_digit(16).expect("checked as a hex digit"));
            n = match n.checked_mul(16).and_then(|n| n.checked_add(digit)) {
                Some(n) => n,
                None => return Err(Stop::Malformed(CHUNK_SIZE_TOO_LARGE, size.to_vec())),
            };
        }
        Ok(n)
    }

    fn chunk(c: &mut Cursor<'_>, ending: bool, chunk_line: usize, limits: Limits) -> Result<Parsed, Stop> {
        if c.hint.lines {
            // In the trailers after the last chunk
            let hint = c.hint;
            c.pos = hint.line;
            header_lines(c, limits, hint.total, hint.count, BROKEN_CHUNK, None)?;
            return Ok(empty());
        }
        if ending {
            // The CRLF after the data of the previous chunk
            for expected in *b"\r\n" {
                match c.bytes.get(c.pos) {
                    None => return Err(Stop::More(BAD_CHUNK_ENDING)),
                    Some(&b) if b == expected => c.pos += 1,
                    Some(_) => return malformed(BAD_CHUNK_ENDING),
                }
            }
        }
        let line = c.line(chunk_line, CHUNK_LINE_TOO_LONG, BROKEN_CHUNK)?;
        let size = chunk_size(line)?;
        if size == 0 {
            header_lines(c, limits, 0, 0, BROKEN_CHUNK, None)?;
        }
        Ok(Parsed { chunk_size: size, ..empty() })
    }

    /// How far a server may pass the bytes it has read ahead to its reader: see [`message_bytes`]
    #[pascal_record(name = "THttpMessageBytes")]
    pub struct MessageBytes {
        /// The bytes to pass, from the start
        pub count: i32,
        /// Whether the bytes after the last LF passed are all CR (true when none are)
        pub blank: bool,
    }

    /// The bytes `start..stop` of `buffer`
    fn range(buffer: &[u8], start: i32, stop: i32) -> Result<&[u8], PasError> {
        usize::try_from(start)
            .ok()
            .zip(usize::try_from(stop).ok())
            .and_then(|(a, b)| buffer.get(a..b))
            .ok_or_else(|| PasError::argument("invalid HTTP buffer range"))
    }

    fn run(
        bytes: &[u8],
        resume: &Resume,
        parse: impl FnOnce(&mut Cursor<'_>) -> Result<Parsed, Stop>,
    ) -> Parsed {
        let mut c = Cursor::new(bytes, Progress::from_record(resume, bytes.len()));
        let mut parsed = finish(parse(&mut c));
        if parsed.state == DONE {
            // The buffer of THttpReader is an array of Pascal, shorter than 2 GiB
            parsed.consumed = i32::try_from(c.pos).expect("a Pascal array is shorter than 2 GiB");
        } else if parsed.state == MORE {
            parsed.resume = c.progress.record();
        }
        parsed
    }

    /// Parses the head of a request (`request`) or of a response from the bytes
    /// `start..stop` of `buffer`, with the limits of `THttpLimits`. `resume` is the state an
    /// earlier call on the same start returned with more bytes needed, or all zero.
    #[pascal_function]
    #[allow(clippy::too_many_arguments)]
    pub fn parse_head(
        buffer: &[u8],
        start: i32,
        stop: i32,
        request: bool,
        max_start_line: i32,
        max_header_line: i32,
        max_header_bytes: i32,
        max_header_count: i32,
        resume: Resume,
    ) -> Result<Parsed, PasError> {
        let limits = Limits::new(max_start_line, max_header_line, max_header_bytes, max_header_count);
        Ok(run(range(buffer, start, stop)?, &resume, |c| head(c, request, limits)))
    }

    /// Parses a chunk size line from the bytes `start..stop` of `buffer`, after the CRLF that
    /// ends the previous chunk's data (`ending`), and the trailers after the last chunk. `resume`
    /// is as in [`parse_head`].
    #[pascal_function]
    #[allow(clippy::too_many_arguments)]
    pub fn parse_chunk(
        buffer: &[u8],
        start: i32,
        stop: i32,
        ending: bool,
        max_chunk_line: i32,
        max_header_line: i32,
        max_header_bytes: i32,
        max_header_count: i32,
        resume: Resume,
    ) -> Result<Parsed, PasError> {
        let limits = Limits::new(1, max_header_line, max_header_bytes, max_header_count);
        let chunk_line = usize::try_from(max_chunk_line).unwrap_or(0);
        Ok(run(range(buffer, start, stop)?, &resume, |c| chunk(c, ending, chunk_line, limits)))
    }

    /// The bytes from `start` up to the first empty line (`blank` says that the bytes before
    /// `start` since the last LF are all CR), or up to `stop` when no line ends empty there. A
    /// request head and a chunked body end with an empty line, so a server that passes no more
    /// keeps the next request's bytes (design/http.md 5.5). A line of CRs counts as empty: it is
    /// malformed, and it only makes the count shorter.
    #[pascal_function]
    pub fn message_bytes(buffer: &[u8], start: i32, stop: i32, blank: bool) -> Result<MessageBytes, PasError> {
        let bytes = range(buffer, start, stop)?;
        let mut blank = blank;
        for (at, &byte) in bytes.iter().enumerate() {
            if byte == b'\n' {
                if blank {
                    let count = i32::try_from(at + 1).expect("the range came from i32 bounds");
                    return Ok(MessageBytes { count, blank });
                }
                blank = true;
            } else if byte != b'\r' {
                blank = false;
            }
        }
        Ok(MessageBytes { count: stop - start, blank })
    }
}

#[cfg(test)]
mod tests {
    use super::native::message_bytes;

    // A head split at any point is passed up to its empty line and no further: the state
    // carried between the calls finds the end that one call over all the bytes finds.
    #[test]
    fn message_bytes_stop_at_the_empty_line_across_calls() {
        let bytes = b"\r\nGET / HTTP/1.1\r\nHost: a\r\n\r\nGET /next";
        let first = message_bytes(bytes, 0, 38, true).expect("the range is valid");
        assert_eq!((first.count, first.blank), (2, true));
        // The reader stops reading once the head is complete, so the first call that reaches
        // the empty line is the last.
        for split in 3..38 {
            let head = message_bytes(bytes, 2, split, true).expect("the range is valid");
            let passed = if 2 + head.count == 29 {
                head.count
            } else {
                assert_eq!(head.count, split - 2, "{split}");
                let rest = message_bytes(bytes, split, 38, head.blank).expect("the range is valid");
                head.count + rest.count
            };
            assert_eq!(passed, 27, "{split}");
        }
    }

    // Data with no empty line passes whole and says whether its last line so far is blank.
    #[test]
    fn message_bytes_report_the_blank_state_at_the_end() {
        let cases: [(&[u8], bool, bool); 4] =
            [(b"ab\r\n", false, true), (b"ab\r\n\r", false, true), (b"\r", true, true), (b"\r\nx", false, false)];
        for (idx, (bytes, blank, after)) in cases.into_iter().enumerate() {
            let stop = i32::try_from(bytes.len()).expect("short case");
            let passed = message_bytes(bytes, 0, stop, blank).expect("the range is valid");
            assert_eq!((passed.count, passed.blank), (stop, after), "{idx}");
        }
    }
}
