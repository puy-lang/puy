//! The input buffer of `Read` / `ReadLn` / `Eof` / `Eoln` and of the standard input stream
//! (`docs/spec/semantics.md` 6.2, `docs/spec/bytecode.md` 2.17, 2.22; `docs/design/stdlib.md`
//! 3.7).
//!
//! The VM keeps the bytes the host gave and not read yet; the lines of `ReadLn` are cut from them
//! here (the line break is `LF`, with a `CR` before it) and decoded from UTF-8 (an invalid
//! sequence becomes U+FFFD) once their text is read, and the stream reads the same bytes, so that
//! the two read in turn. The text of an ASCII line is its bytes, read where they are.
//! The instructions are restartable: one that needs more bytes asks the host for them and runs
//! again from the start once they are in the buffer (the position it reached is kept here).

use std::cell::RefCell;
use std::collections::VecDeque;
use std::future::Future;
use std::ops::Range;
use std::pin::Pin;
use std::rc::Rc;
use std::task::{Context, Poll};

use puy_ext::scan;
use puy_host::{HostError, HostFuture};

use super::heap::{OutOfMemory, try_extend, try_reserve};
use super::strconv::is_blank;
use super::task::{TaskId, TaskState, TokenWait};
use super::{Extra, Isolate, PStr, RtError, Step, oom, rt};
use crate::bytecode::MAX_STRING_LEN;
use crate::bytecode::{exc, op};

/// The most bytes asked of the host at a time.
pub(super) const READ_CHUNK: usize = 64 * 1024;

/// What the VM holds of standard input.
#[derive(Debug, Default)]
pub(super) struct InputBuf {
    /// The bytes from the host, read from `head` on (the current line, if any, starts there).
    raw: Vec<u8>,
    head: usize,
    /// Where the search for the next line break goes on (none in `head..scanned`).
    scanned: usize,
    /// The current line, which starts at `head`.
    /// `None` once the line break has been read (or before the first line).
    line: Option<Line>,
    /// The host returned no bytes (the end of input; not asked again).
    eof: bool,
}

/// A line cut from the bytes at `head`.
#[derive(Debug)]
struct Line {
    text: Text,
    /// Its bytes without the line break, and with it.
    text_len: usize,
    len: usize,
    /// The position (in code units) once a read has started. An unread line has no position yet,
    /// even if empty.
    pos: Option<usize>,
}

/// The code units of a line, without its line break.
#[derive(Debug)]
enum Text {
    /// Not looked at: nothing has been read from the line.
    Unread,
    /// All below U+0080: the bytes of the line, not copied.
    Ascii,
    /// Decoded from the bytes ([`decode`]).
    Units(Vec<u16>),
    /// Read to the end: nothing is left before the line break.
    Read,
}

impl Text {
    /// The text of the UTF-8 `bytes`; `None` if it is longer than a string can be, or there is no
    /// memory for it.
    fn of(bytes: &[u8]) -> Option<Text> {
        if bytes.is_ascii() {
            return (bytes.len() <= MAX_STRING_LEN).then_some(Text::Ascii);
        }
        // A UTF-16 code unit takes at least one byte, so the count is at most the bytes'
        let mut count = 0;
        decode(bytes, |_, _| count += 1);
        let mut units = Vec::new();
        if count > MAX_STRING_LEN || try_reserve(&mut units, count).is_err() {
            return None;
        }
        decode(bytes, |u, _| units.push(u));
        Some(Text::Units(units))
    }
}

/// The code units of a line a read has started on, borrowed.
#[derive(Clone, Copy)]
enum Units<'a> {
    Ascii(&'a [u8]),
    Utf16(&'a [u16]),
}

impl Units<'_> {
    fn len(self) -> usize {
        match self {
            Units::Ascii(a) => a.len(),
            Units::Utf16(u) => u.len(),
        }
    }

    fn get(self, i: usize) -> Option<u16> {
        match self {
            Units::Ascii(a) => a.get(i).map(|&b| b.into()),
            Units::Utf16(u) => u.get(i).copied(),
        }
    }

    fn string(self, range: Range<usize>) -> Result<PStr, OutOfMemory> {
        match self {
            Units::Ascii(a) => PStr::ascii(&a[range]),
            Units::Utf16(u) => PStr::from_units(&u[range]),
        }
    }

    /// The first word from `pos` on, up to a blank or the end (empty, at the end, if there is none).
    fn word_from(self, pos: usize) -> Range<usize> {
        match self {
            Units::Ascii(a) => word_from(a, pos),
            Units::Utf16(u) => word_from(u, pos),
        }
    }

    /// Whether there is nothing but blanks from `pos` on.
    fn is_blank_from(self, pos: usize) -> bool {
        match self {
            Units::Ascii(a) => skip_blanks(a, pos) == a.len(),
            Units::Utf16(u) => skip_blanks(u, pos) == u.len(),
        }
    }
}

/// The first position from `pos` on that is not blank (the end if there is none).
fn skip_blanks<T: Copy + Into<u16>>(units: &[T], mut pos: usize) -> usize {
    while pos < units.len() && is_blank(units[pos].into()) {
        pos += 1;
    }
    pos
}

/// [`Units::word_from`] in either form.
fn word_from<T: Copy + Into<u16>>(units: &[T], pos: usize) -> Range<usize> {
    let start = skip_blanks(units, pos);
    let mut end = start;
    while end < units.len() && !is_blank(units[end].into()) {
        end += 1;
    }
    start..end
}

/// What an instruction needs before it can go on.
enum Need {
    /// More bytes from the host.
    Input,
    /// A line longer than a string can be.
    TooLong,
}

/// The `Char` of `Read` at the end of a line (the line break; `docs/spec/semantics.md` 6.2).
const LINE_BREAK: u16 = 10;

/// Decodes the UTF-8 `bytes` (each invalid sequence one U+FFFD, as `String::from_utf8_lossy`),
/// giving each UTF-16 code unit with the offset of the bytes it came from.
fn decode(bytes: &[u8], mut f: impl FnMut(u16, usize)) {
    let mut base = 0;
    for chunk in bytes.utf8_chunks() {
        let valid = chunk.valid();
        for (i, c) in valid.char_indices() {
            let mut buf = [0; 2];
            for u in c.encode_utf16(&mut buf) {
                f(*u, base + i);
            }
        }
        base += valid.len();
        if !chunk.invalid().is_empty() {
            f(0xFFFD, base);
            base += chunk.invalid().len();
        }
    }
}

/// The offset in the UTF-8 `bytes` of the code unit `pos` of their decoding ([`decode`]); in the
/// middle of a surrogate pair, the offset of the character after it. The length at the end.
fn byte_offset(bytes: &[u8], pos: usize) -> usize {
    let mut index = 0;
    let mut found = None;
    decode(bytes, |u, offset| {
        if found.is_none() && index >= pos && !(0xDC00..=0xDFFF).contains(&u) {
            found = Some(offset);
        }
        index += 1;
    });
    found.unwrap_or(bytes.len())
}

impl InputBuf {
    /// The current line, or what is needed first (`Ok(None)` at the end of input).
    fn current(&mut self) -> Result<Option<&mut Line>, Need> {
        if self.line.is_none() {
            self.cut_line()?;
        }
        Ok(self.line.as_mut())
    }

    /// Cuts the line at `head` from the bytes into `line`, leaving it unset at the end of input.
    fn cut_line(&mut self) -> Result<(), Need> {
        let start = self.head;
        let from = self.scanned.max(start);
        let (text_end, end) = match scan::first_index(&self.raw[from..], b'\n') {
            Some(i) => {
                let lf = from + i;
                let text_end = if lf > start && self.raw[lf - 1] == b'\r' {
                    lf - 1
                } else {
                    lf
                };
                (text_end, lf + 1)
            }
            None if !self.eof => {
                self.scanned = self.raw.len();
                return Err(Need::Input);
            }
            // The last line, without a line break
            None if start < self.raw.len() => (self.raw.len(), self.raw.len()),
            None => return Ok(()),
        };
        self.line = Some(Line {
            text: Text::Unread,
            text_len: text_end - start,
            len: end - start,
            pos: None,
        });
        Ok(())
    }

    /// Starts or goes on with a read of the current line: its code units, and the position in them.
    /// `Ok(None)` at the end of input.
    // Inlined, as each number and character is read through it; the start of a line is apart
    #[inline(always)]
    fn reading(&mut self) -> Result<Option<(Units<'_>, &mut usize)>, Need> {
        if self.line.as_ref().is_none_or(|line| line.pos.is_none()) {
            self.start_reading()?;
        }
        let Some(line) = &mut self.line else {
            return Ok(None);
        };
        let units = match &line.text {
            Text::Units(u) => Units::Utf16(u),
            Text::Read => Units::Ascii(&[]),
            Text::Ascii => Units::Ascii(&self.raw[self.head..self.head + line.text_len]),
            Text::Unread => unreachable!("`start_reading` looks at the text of a line first"),
        };
        Ok(Some((units, line.pos.get_or_insert(0))))
    }

    /// Looks at the text of the current line and sets the position to its start, if there is a
    /// line.
    fn start_reading(&mut self) -> Result<(), Need> {
        let start = self.head;
        let Some(line) = self.current()? else {
            return Ok(());
        };
        line.pos = Some(0);
        let end = start + line.text_len;
        match Text::of(&self.raw[start..end]) {
            Some(text) => {
                if let Some(line) = &mut self.line {
                    line.text = text;
                }
                Ok(())
            }
            None => {
                // The line is dropped, as it could not be read
                self.next_line();
                Err(Need::TooLong)
            }
        }
    }

    /// Drops the current line with its line break (the next is read from the bytes after it).
    fn next_line(&mut self) {
        if let Some(line) = self.line.take() {
            self.head += line.len;
            self.scanned = self.head;
        }
    }

    /// A word for a number: blanks are skipped (line ends too when `cross`: in `Read`), then up
    /// to the next blank or line end. `''` when there is none (or at the end of input).
    fn word(&mut self, cross: bool) -> Result<Result<PStr, OutOfMemory>, Need> {
        loop {
            let Some((units, pos)) = self.reading()? else {
                return Ok(PStr::from_units(&[]));
            };
            let word = units.word_from(*pos);
            *pos = word.end;
            if word.is_empty() && cross {
                self.next_line();
                continue;
            }
            return Ok(units.string(word));
        }
    }

    /// From the position to the end of the line (`''` at the end of input).
    fn rest(&mut self) -> Result<Result<PStr, OutOfMemory>, Need> {
        let Some((units, pos)) = self.reading()? else {
            return Ok(PStr::from_units(&[]));
        };
        let start = std::mem::replace(pos, units.len());
        if start > 0 || matches!(units, Units::Ascii(_)) {
            return Ok(units.string(start..units.len()));
        }
        // The whole of a line that is not ASCII: its units become the string
        if let Some(Line { text, pos, .. }) = &mut self.line
            && let Text::Units(units) = std::mem::replace(text, Text::Read)
        {
            *pos = Some(0);
            return Ok(Ok(PStr::Utf16(units)));
        }
        Ok(PStr::from_units(&[]))
    }

    /// One code unit; the line break at the end of a line (`Read` then goes on with the next
    /// line, when `consume`: in `Read`). `None` at the end of input.
    fn char(&mut self, consume: bool) -> Result<Option<u16>, Need> {
        let Some((units, pos)) = self.reading()? else {
            return Ok(None);
        };
        if let Some(u) = units.get(*pos) {
            *pos += 1;
            return Ok(Some(u));
        }
        if consume {
            self.next_line();
        }
        Ok(Some(LINE_BREAK))
    }

    /// The end of `ReadLn`: the rest of the line is dropped (a line is read and dropped if none is
    /// in the buffer).
    fn end_line(&mut self) -> Result<(), Need> {
        if self.current()?.is_some() {
            self.next_line();
        }
        Ok(())
    }

    /// Drops the rest of the current line after an exception leaves a `ReadLn` statement.
    pub(super) fn drop_line(&mut self) {
        self.next_line();
    }

    /// `Eof`: no unread line and no more bytes. In a line read from already, trailing blanks
    /// do not count (a last line `1 2 ` ends a `Read` loop after the `2`).
    fn at_eof(&mut self) -> Result<bool, Need> {
        let Some(line) = self.current()? else {
            return Ok(true);
        };
        // An unread line is still available to ReadLn, even when it is empty.
        if line.pos.is_none() {
            return Ok(false);
        }
        let len = line.len;
        if let Some((units, pos)) = self.reading()?
            && !units.is_blank_from(*pos)
        {
            return Ok(false);
        }
        // A byte after the line is the start of the next one
        let after = self.head + len;
        if after < self.raw.len() {
            return Ok(false);
        }
        if self.eof {
            return Ok(true);
        }
        Err(Need::Input)
    }

    /// `Eoln`: at the end of a line, or `Eof`.
    fn at_eoln(&mut self) -> Result<bool, Need> {
        let Some(line) = self.current()? else {
            return Ok(true);
        };
        // A line not read from is not looked at
        if line.pos.is_none() {
            return Ok(line.text_len == 0);
        }
        Ok(self
            .reading()?
            .is_none_or(|(units, pos)| *pos == units.len()))
    }

    /// How many bytes the standard input stream (`ConsoleRead`) can read now, up to `max`, from
    /// where `Read` / `ReadLn` stopped (the rest of a line read from, and its line break, come
    /// first); 0 at the end of input. Reads nothing: [`InputBuf::take`] does, once the bytes may
    /// be written.
    fn available(&mut self, max: usize) -> Result<usize, Need> {
        // The position in a line read from becomes the position in the bytes (the same bytes
        // are left to read, so doing it again changes nothing)
        if let Some(line) = self.line.take() {
            let pos = line.pos.unwrap_or_default();
            self.head += match line.text {
                Text::Unread | Text::Ascii => pos,
                Text::Read => line.text_len,
                Text::Units(_) => byte_offset(&self.raw[self.head..self.head + line.text_len], pos),
            };
            self.scanned = self.head;
        }
        let avail = self.raw.len() - self.head;
        if avail == 0 && max > 0 && !self.eof {
            return Err(Need::Input);
        }
        Ok(avail.min(max))
    }

    /// Reads `n` bytes [`InputBuf::available`] said there are.
    fn take(&mut self, n: usize) -> &[u8] {
        let start = self.head;
        self.head += n;
        self.scanned = self.scanned.max(self.head);
        &self.raw[start..self.head]
    }

    /// Stores bytes from the host (none: the end of input).
    pub(super) fn receive(&mut self, bytes: &[u8]) -> Result<(), RtError> {
        if bytes.is_empty() {
            self.eof = true;
            return Ok(());
        }
        // The bytes before `head` have been read
        self.raw.drain(..self.head);
        self.scanned -= self.head;
        self.head = 0;
        try_extend(&mut self.raw, bytes).map_err(|OutOfMemory| oom())
    }
}

/// The message of a read of standard input in an isolate other than the main one
/// (`docs/spec/isolates.md` 15.1).
const STDIN_NOT_MAIN: &str = "standard input can only be read in the main isolate";

/// `EInOutError` of a failed read (`ErrorCode` 0: not an OS error).
pub(super) fn input_error(message: String) -> RtError {
    RtError {
        class: exc::IN_OUT_ERROR,
        message,
        extra: Extra::Int(0),
    }
}

/// The number standard input is known by among the locks (`docs/spec/tasks.md` 11.1): the edges
/// of the waits for it and the end of its owner follow the rules of a lock (7.2, 9.2). The
/// numbers `Puy.Tasks` gives its locks are never negative.
pub(super) const STDIN_LOCK: i64 = i64::MIN;

/// The read of the host in flight, shared by the isolate and the task waiting for it.
type SharedRead = Rc<RefCell<Option<HostFuture<Vec<u8>>>>>;

/// Who reads standard input (`docs/spec/tasks.md` 11.1).
#[derive(Default)]
pub(super) struct Stdin {
    /// The read of the host (`Console::read`) not done yet. The isolate owns it, not a task: a
    /// task that stops waiting for it (a deadline) leaves it to go on, and the next read takes
    /// its bytes.
    read: SharedRead,
    /// The task holding standard input through an input statement or a single input instruction.
    owner: Option<TaskId>,
    /// The tasks waiting for it, in turn, with the token each waits on (some may have stopped
    /// waiting since).
    waiters: VecDeque<(TaskId, i64)>,
}

/// A task's wait for the read in flight ([`Stdin::read`]): done when the read is, which then
/// leaves the isolate. Dropped (a deadline), it leaves the read in flight.
struct ReadWait(SharedRead);

impl Future for ReadWait {
    type Output = Result<Vec<u8>, HostError>;

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        let mut slot = self.0.borrow_mut();
        // Only the task holding standard input waits for the read, and only until it is done
        let read = slot
            .as_mut()
            .expect("a read is in flight while a task waits for it");
        let r = read.as_mut().poll(cx);
        if r.is_ready() {
            *slot = None;
        }
        r
    }
}

/// What an instruction writes to `rA`.
enum Out {
    Nothing,
    Str(Result<PStr, OutOfMemory>),
    Int(i64),
}

impl Isolate {
    /// The intrinsics of 2.17 (`id`; `pc` is this instruction, `next` the one after it).
    pub(super) fn input_op(&mut self, id: u8, ra: usize, pc: u32, next: u32) -> Step {
        if id == op::intr::FLUSH_OUT {
            return self.flush_out(next);
        }
        if !self.is_main() {
            return Step::Error(input_error(STDIN_NOT_MAIN.into()));
        }
        if let Some(step) = self.take_stdin(pc) {
            return step;
        }
        let depth = self.task.frames.len();
        let r: Result<Out, Need> = match id {
            op::intr::READ_WORD => self.input.word(!self.task.in_readln(depth)).map(Out::Str),
            op::intr::READ_REST => self.input.rest().map(Out::Str),
            op::intr::READ_BEGIN | op::intr::READ_LN_BEGIN => {
                self.task.read_scopes.push(super::task::ReadScope {
                    depth,
                    newline: id == op::intr::READ_LN_BEGIN,
                });
                Ok(Out::Nothing)
            }
            op::intr::READ_CHAR => match self.input.char(!self.task.in_readln(depth)) {
                Ok(Some(u)) => Ok(Out::Int(u as i64)),
                Ok(None) => return Step::Error(input_error("read past end of input".into())),
                Err(n) => Err(n),
            },
            op::intr::READ_END | op::intr::READ_LN_END => {
                let finished = if id == op::intr::READ_LN_END {
                    self.input.end_line()
                } else {
                    Ok(())
                };
                finished.map(|()| {
                    self.task.read_scopes.pop();
                    Out::Nothing
                })
            }
            op::intr::IN_EOF => self.input.at_eof().map(|b| Out::Int(b as i64)),
            op::intr::IN_EOLN => self.input.at_eoln().map(|b| Out::Int(b as i64)),
            _ => return Step::Fatal(format!("unknown input intrinsic {id}")),
        };
        match r {
            Ok(out) => {
                match out {
                    Out::Nothing => {}
                    Out::Int(v) => self.task.regs[ra] = v,
                    Out::Str(text) => {
                        let s = match text.map_err(|_| oom()).and_then(|p| self.alloc_string(p)) {
                            Ok(s) => s,
                            Err(e) => return Step::Error(e),
                        };
                        if let Err(e) = self.put(ra, s) {
                            return Step::Fatal(e.message);
                        }
                    }
                }
                self.task.frames.last_mut().expect("a frame runs").pc = next;
                self.release_stdin();
                Step::Continue
            }
            Err(need) => self.need(need, pc),
        }
    }

    /// The input stream's and output streams' intrinsics of 2.22 (`ConsoleRead`, `ConsoleWrite`,
    /// `ConsoleWriteError`): `rA :=` the bytes moved between the byte array `rB` (0 is empty) from
    /// `r(B+1)`, `r(B+2)` of them, and the VM's buffers. `pc` is this instruction, `next` the one
    /// after it.
    pub(super) fn console_op(&mut self, id: u8, ra: usize, rb: usize, pc: u32, next: u32) -> Step {
        let regs = &self.task.regs;
        let (buf, index, count) = (regs[rb], regs[rb + 1], regs[rb + 2]);
        let checked = self.heap.bytes_of(buf).map(<[u8]>::len).map_err(Into::into);
        let checked = checked.and_then(|len| super::check_array_range(index, count, len));
        if let Err(e) = checked {
            return e.into_step();
        }
        // In range, so they fit in `usize`
        let (index, count) = (index as usize, count as usize);
        let moved = match id {
            op::intr::CONSOLE_READ => {
                if !self.is_main() {
                    return Step::Error(input_error(STDIN_NOT_MAIN.into()));
                }
                if let Some(step) = self.take_stdin(pc) {
                    return step;
                }
                let n = match self.input.available(count) {
                    Ok(n) => n,
                    Err(need) => return self.need(need, pc),
                };
                // The array is written in place, as `BytesCopy` writes; checked before a byte is
                // read, so that a failure leaves the input as it was
                if let Err(e) = self.heap.check_slots(buf, index as i64, (index + n) as i64) {
                    return super::RefError::from(e).into_step();
                }
                if n > 0
                    && let Err(e) = self.own_elems(buf)
                {
                    return e.into_step();
                }
                let bytes = self.input.take(n);
                match self.heap.bytes_of_mut(buf) {
                    Ok(dst) => dst[index..index + n].copy_from_slice(bytes),
                    Err(e) => return Step::Fatal(e.message),
                }
                n
            }
            op::intr::CONSOLE_WRITE | op::intr::CONSOLE_WRITE_ERROR => {
                if let Err(e) = self
                    .heap
                    .check_slots(buf, index as i64, (index + count) as i64)
                {
                    return super::RefError::from(e).into_step();
                }
                let mut data = Vec::new();
                match self.heap.bytes_of(buf) {
                    Ok(b) => {
                        if try_extend(&mut data, &b[index..index + count]).is_err() {
                            return Step::Error(oom());
                        }
                    }
                    Err(e) => return Step::Fatal(e.message),
                }
                self.task.regs[ra] = count as i64;
                return if id == op::intr::CONSOLE_WRITE {
                    self.write_out(&data, next)
                } else {
                    self.write_err(&data, pc, next)
                };
            }
            _ => return Step::Fatal(format!("unknown console intrinsic {id}")),
        };
        self.task.regs[ra] = moved as i64;
        self.task.frames.last_mut().expect("a frame runs").pc = next;
        self.release_stdin();
        Step::Continue
    }

    /// Takes standard input for the running task before an input instruction at `pc`
    /// (`docs/spec/tasks.md` 11.1): `None` when the task holds it. Otherwise the task waits in
    /// turn and runs the instruction again once it is handed standard input.
    fn take_stdin(&mut self, pc: u32) -> Option<Step> {
        let me = self.sched.current;
        let owner = match self.stdin.owner {
            None => {
                self.stdin.owner = Some(me);
                return None;
            }
            Some(o) if o == me => return None,
            Some(o) => o,
        };
        // Known as a lock while a task waits for it, so that the waits' edges reach its owner
        self.sched.lock_owner(STDIN_LOCK, owner, true);
        let token = self.sched.new_token();
        let step = self.wait_lock(token, STDIN_LOCK, pc);
        if matches!(step, Step::Waiting) {
            self.stdin.waiters.push_back((me, token));
        }
        Some(step)
    }

    /// The running task lets go of standard input if it holds it outside an input statement
    /// (an input instruction is done, the statement ended, or an exception left them), handing
    /// it to the first task waiting for it.
    pub(super) fn release_stdin(&mut self) {
        if self.stdin.owner != Some(self.sched.current) || !self.task.read_scopes.is_empty() {
            return;
        }
        self.stdin_left(self.sched.current);
    }

    /// The task `id` no longer holds standard input (it let go, or finished): the first task
    /// still waiting for it gets it.
    pub(super) fn stdin_left(&mut self, id: TaskId) {
        if self.stdin.owner != Some(id) {
            return;
        }
        self.stdin.owner = None;
        self.sched.lock_owner(STDIN_LOCK, id, false);
        while let Some((w, token)) = self.stdin.waiters.pop_front() {
            let waits = self.sched.state(w)
                == Some(TaskState::Token {
                    token,
                    wait: TokenWait::Lock(STDIN_LOCK),
                });
            if waits {
                self.stdin.owner = Some(w);
                if !self.stdin.waiters.is_empty() {
                    self.sched.lock_owner(STDIN_LOCK, w, true);
                }
                self.sched.make_ready(w);
                return;
            }
        }
    }

    /// The read of the host to wait for, started if none is in flight (`None`: there is no
    /// `Console`).
    pub(super) fn stdin_read(&mut self) -> Option<HostFuture<Vec<u8>>> {
        let shared = Rc::clone(&self.stdin.read);
        if shared.borrow().is_none() {
            let console = self.host.console.as_mut()?;
            *shared.borrow_mut() = Some(console.read(READ_CHUNK));
        }
        Some(Box::pin(ReadWait(shared)))
    }

    /// Goes on with what an instruction at `pc` needs: asks the host for more input (and runs the
    /// instruction again once it is in the buffer), or fails.
    fn need(&mut self, need: Need, pc: u32) -> Step {
        match need {
            Need::Input => self.request_input(pc),
            Need::TooLong => Step::Error(rt(exc::OUT_OF_MEMORY, "out of memory")),
        }
    }
}
