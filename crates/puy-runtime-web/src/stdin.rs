//! The section `stdin` (M7-9): the standard input of a run that the page's JavaScript writes to
//! while the program runs (`docs/spec/web.md` 4.2; `docs/design/host-control.md` 4).
//!
//! A section of the runtime (`docs/spec/web.md` 2): its imports are in the section `stdin` of
//! `crate::imports` and of the glue, its capabilities go into the `HostSet` through [`install`]
//! and its extensions into the runtime's set through [`extend`].
//!
//! With the glue's option `stdin: { pipe: true }`, the glue calls [`puy_stdin_pipe`] before it
//! makes the `HostSet` (as it calls `puy_network`): the run's standard input is then one
//! `puy_host::InputPipe`, whose reader the console of each isolate reads (only the main isolate
//! reads standard input; `docs/spec/isolates.md` 15.1) and whose writer the glue's
//! [`puy_stdin_write`] and [`puy_stdin_close`] write to. The pipe holds at most its limit of
//! unread bytes: the glue keeps the rest of a write, and the runtime tells it with the import
//! `puy_stdin_space` when the program has read some (or the pipe can take no more). The fixed
//! input (a string or bytes) does not go through here: it stays the record of the options read by
//! `crate::host::JsConsole`.

use std::cell::RefCell;
use std::sync::Arc;
use std::task::{Context, Wake, Waker};

use puy_host::{Console, HostFuture, HostSet, InputPipe, InputReader, InputWriter, OutStream};

/// The two ends of the run's pipe.
struct Pipe {
    writer: InputWriter,
    reader: Arc<InputReader>,
}

thread_local! {
    // The pipe of the run of this instance (`puy_stdin_pipe`), read by the console of every
    // isolate
    static PIPE: RefCell<Option<Pipe>> = const { RefCell::new(None) };
}

// The results of the exports of the section (`docs/spec/web.md` 3.1)
/// The pipe was made, or closed.
#[cfg_attr(
    not(any(test, all(target_arch = "wasm32", target_os = "unknown"))),
    allow(dead_code)
)]
pub const STDIN_DONE: i32 = 0;
/// The limit of `puy_stdin_pipe` is not a positive number: no pipe was made.
#[cfg_attr(
    not(any(test, all(target_arch = "wasm32", target_os = "unknown"))),
    allow(dead_code)
)]
pub const STDIN_BAD_LIMIT: i32 = 1;
/// `puy_stdin_write`: the run has no pipe, or the pipe is closed (nothing taken). The reader is
/// not dropped while the instance lives (this section keeps it), so it is never gone.
#[cfg_attr(
    not(any(test, all(target_arch = "wasm32", target_os = "unknown"))),
    allow(dead_code)
)]
pub const STDIN_REFUSED: i32 = -1;

/// Adds the section's capabilities to the `HostSet` of an isolate: with a pipe, a console that
/// reads it and writes as the browser's console does.
pub(crate) fn install(host: &mut HostSet) {
    let Some(reader) = PIPE.with_borrow(|p| p.as_ref().map(|p| Arc::clone(&p.reader))) else {
        return;
    };
    if let Some(inner) = host.console.take() {
        host.console = Some(Box::new(PipeConsole { inner, reader }));
    }
}

/// Adds the section's extensions to the runtime's set.
pub(crate) fn extend(set: puy_core::ext::ExtensionSet) -> puy_core::ext::ExtensionSet {
    set
}

/// The console of a run with a pipe: the output of the console it wraps, the input of the pipe.
struct PipeConsole {
    inner: Box<dyn Console>,
    reader: Arc<InputReader>,
}

impl Console for PipeConsole {
    fn write(&mut self, stream: OutStream, bytes: &[u8]) -> HostFuture<()> {
        self.inner.write(stream, bytes)
    }

    fn write_in_place(&mut self, stream: OutStream, bytes: &[u8]) -> HostFuture<()> {
        self.inner.write_in_place(stream, bytes)
    }

    fn read(&mut self, max: usize) -> HostFuture<Vec<u8>> {
        self.reader.read(max)
    }
}

/// Tells the glue that the pipe can take more (or none at all any more).
struct Space;

impl Wake for Space {
    fn wake(self: Arc<Self>) {
        notify_space();
    }
}

#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
fn notify_space() {
    // SAFETY: an import without pointers
    unsafe { crate::imports::puy_stdin_space() }
}

#[cfg(test)]
thread_local! {
    // How many times the glue would have been told (the unit tests)
    static SPACE_NOTES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
fn notify_space() {
    #[cfg(test)]
    SPACE_NOTES.set(SPACE_NOTES.get() + 1);
}

/// Makes the run's standard input a pipe of at most `limit` unread bytes (`limit` is past the
/// memory of the instance: as many as it has).
#[cfg_attr(
    not(any(test, all(target_arch = "wasm32", target_os = "unknown"))),
    allow(dead_code)
)]
fn set_pipe(limit: f64) -> i32 {
    // NaN is not a limit either
    if limit.is_nan() || limit < 1.0 {
        return STDIN_BAD_LIMIT;
    }
    // `as` saturates a number past `usize`
    let (writer, reader) = InputPipe::new(limit as usize);
    PIPE.set(Some(Pipe {
        writer,
        reader: Arc::new(reader),
    }));
    STDIN_DONE
}

/// Writes as many of `bytes` as the pipe takes: how many it took, or [`STDIN_REFUSED`]. When it
/// took fewer than all, the glue is told (`puy_stdin_space`) once it can take more.
#[cfg_attr(
    not(any(test, all(target_arch = "wasm32", target_os = "unknown"))),
    allow(dead_code)
)]
fn write(bytes: &[u8]) -> i32 {
    PIPE.with_borrow(|p| {
        let Some(p) = p else {
            return STDIN_REFUSED;
        };
        let Ok(n) = p.writer.write(bytes) else {
            return STDIN_REFUSED;
        };
        if n < bytes.len() {
            // Ready at once when the program read in between: the glue goes on as told
            let waker = Waker::from(Arc::new(Space));
            if p.writer
                .poll_space(&mut Context::from_waker(&waker))
                .is_ready()
            {
                notify_space();
            }
        }
        // The glue writes at most 64 KiB at a time (`docs/spec/web.md` 3.1)
        i32::try_from(n).unwrap_or(i32::MAX)
    })
}

/// Closes the pipe: the program reads the end after the bytes written.
#[cfg_attr(
    not(any(test, all(target_arch = "wasm32", target_os = "unknown"))),
    allow(dead_code)
)]
fn close() -> i32 {
    PIPE.with_borrow(|p| match p {
        Some(p) => {
            p.writer.close();
            STDIN_DONE
        }
        None => STDIN_REFUSED,
    })
}

/// The export the glue calls for its option `stdin: { pipe: true }` (`docs/spec/web.md` 3.1,
/// 4.2), before it makes the `HostSet`: the run's standard input is a pipe of at most `limit`
/// unread bytes. [`STDIN_DONE`], or [`STDIN_BAD_LIMIT`] (no pipe).
#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
#[unsafe(no_mangle)]
pub extern "C" fn puy_stdin_pipe(limit: f64) -> i32 {
    set_pipe(limit)
}

/// `run.stdin.write`: puts as many of the `len` bytes at `ptr` in the pipe as it takes, and
/// returns how many (the glue keeps the rest until `puy_stdin_space`), or [`STDIN_REFUSED`].
/// Takes the buffer.
///
/// # Safety
///
/// `ptr` and `len` are those of one `puy_alloc`, or `len` is 0.
#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn puy_stdin_write(ptr: *mut u8, len: usize) -> i32 {
    let bytes = if len == 0 {
        Box::default()
    } else {
        // SAFETY: the caller's contract
        unsafe { Box::from_raw(std::ptr::slice_from_raw_parts_mut(ptr, len)) }
    };
    write(&bytes)
}

/// `run.stdin.close`: closes the pipe once the glue has written all before it.
/// [`STDIN_DONE`], or [`STDIN_REFUSED`] when the run has no pipe.
#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
#[unsafe(no_mangle)]
pub extern "C" fn puy_stdin_close() -> i32 {
    close()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::task::Poll;

    /// The bytes a read of the console of an isolate gives at once (`None`: it waits).
    fn read_now(host: &mut HostSet, max: usize) -> Option<Vec<u8>> {
        let mut f = host.console.as_mut().expect("a console").read(max);
        match f.as_mut().poll(&mut Context::from_waker(Waker::noop())) {
            Poll::Ready(r) => Some(r.expect("the pipe reads")),
            Poll::Pending => None,
        }
    }

    /// The console of the browser, standing for `crate::host::JsConsole`, which writes nowhere.
    struct Out;

    impl Console for Out {
        fn write(&mut self, _: OutStream, _: &[u8]) -> HostFuture<()> {
            puy_host::ready(Ok(()))
        }

        fn read(&mut self, _: usize) -> HostFuture<Vec<u8>> {
            puy_host::ready(Ok(b"fixed".to_vec()))
        }
    }

    fn host() -> HostSet {
        let mut host = HostSet {
            console: Some(Box::new(Out)),
            ..HostSet::empty()
        };
        install(&mut host);
        host
    }

    // Without a pipe, the console of the browser stays (the fixed input), and the writes are
    // refused.
    #[test]
    fn without_a_pipe_the_console_stays() {
        PIPE.set(None);
        let mut host = host();
        assert_eq!(read_now(&mut host, 16), Some(b"fixed".to_vec()));
        assert_eq!(write(b"a"), STDIN_REFUSED);
        assert_eq!(close(), STDIN_REFUSED);
    }

    // A limit that is not a positive number makes no pipe.
    #[test]
    fn a_bad_limit_makes_no_pipe() {
        PIPE.set(None);
        for (idx, limit) in [0.0, 0.5, -1.0, f64::NAN].into_iter().enumerate() {
            assert_eq!(set_pipe(limit), STDIN_BAD_LIMIT, "{idx}");
            assert!(PIPE.with_borrow(Option::is_none), "{idx}");
        }
    }

    // With a pipe, the console reads what the glue writes: it waits while the pipe is empty and
    // open, and reads the end once it is closed and read out.
    #[test]
    fn the_console_reads_the_pipe() {
        assert_eq!(set_pipe(16.0), STDIN_DONE);
        let mut host = host();
        assert_eq!(read_now(&mut host, 16), None);
        assert_eq!(write(b"ab"), 2);
        assert_eq!(read_now(&mut host, 16), Some(b"ab".to_vec()));
        assert_eq!(write(b"c"), 1);
        assert_eq!(close(), STDIN_DONE);
        assert_eq!(read_now(&mut host, 16), Some(b"c".to_vec()));
        assert_eq!(read_now(&mut host, 16), Some(Vec::new()));
        // A write after the close is refused
        assert_eq!(write(b"d"), STDIN_REFUSED);
        PIPE.set(None);
    }

    // A write past the limit takes what fits, and the glue is told once the program has read:
    // not before.
    #[test]
    fn a_full_pipe_tells_the_glue_when_read() {
        assert_eq!(set_pipe(4.0), STDIN_DONE);
        let mut host = host();
        SPACE_NOTES.set(0);
        assert_eq!(write(b"abcdef"), 4);
        assert_eq!(SPACE_NOTES.get(), 0);
        assert_eq!(write(b"ef"), 0);
        assert_eq!(read_now(&mut host, 3), Some(b"abc".to_vec()));
        assert_eq!(SPACE_NOTES.get(), 1);
        assert_eq!(write(b"ef"), 2);
        assert_eq!(read_now(&mut host, 16), Some(b"def".to_vec()));
        PIPE.set(None);
    }

    // The writes of a limit larger than the memory make a pipe that takes them all.
    #[test]
    fn a_huge_limit_is_as_many_as_the_memory() {
        assert_eq!(set_pipe(1e300), STDIN_DONE);
        assert_eq!(write(&[b'x'; 100_000]), 100_000);
        PIPE.set(None);
    }
}
