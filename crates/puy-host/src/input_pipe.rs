//! Bounded standard input shared between a host and a console.

use crate::{HostError, HostErrorKind, HostFuture};
use std::collections::VecDeque;
use std::future::poll_fn;
use std::sync::{Arc, Mutex, MutexGuard};
use std::task::{Context, Poll, Waker};

/// Creates a single-writer, single-reader byte pipe.
pub struct InputPipe;

/// The host end of an input pipe. Call `close` to signal end of input.
pub struct InputWriter(Arc<Pipe>);

/// The console end of an input pipe.
pub struct InputReader(Arc<Pipe>);

struct Pipe {
    limit: usize,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    bytes: VecDeque<u8>,
    closed: bool,
    reader_gone: bool,
    reader: Option<Waker>,
    writer: Option<Waker>,
}

impl Pipe {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }
}

impl State {
    fn check_reader(&self) -> Result<(), HostError> {
        if self.reader_gone {
            return Err(HostError::new(
                HostErrorKind::BrokenPipe,
                "the reader of the input pipe is gone",
            ));
        }
        Ok(())
    }
}

impl InputPipe {
    /// Buffers at most `limit` unread bytes, treating zero as one.
    #[allow(clippy::new_ret_no_self)]
    pub fn new(limit: usize) -> (InputWriter, InputReader) {
        let pipe = Arc::new(Pipe {
            limit: limit.max(1),
            state: Mutex::default(),
        });
        (InputWriter(pipe.clone()), InputReader(pipe))
    }
}

impl InputReader {
    /// Reads up to `max` bytes (at least one requested), returning an empty
    /// vector at EOF. As with Console, only one read may wait at a time.
    pub fn read(&self, max: usize) -> HostFuture<Vec<u8>> {
        let pipe = self.0.clone();
        Box::pin(poll_fn(move |cx| {
            let waker = cx.waker().clone();
            let mut state = pipe.lock();
            if state.bytes.is_empty() && !state.closed {
                let previous = state.reader.replace(waker);
                drop(state);
                drop(previous);
                return Poll::Pending;
            }
            let n = max.min(state.bytes.len());
            let bytes = state.bytes.drain(..n).collect();
            let writer = state.writer.take();
            drop(state);
            if let Some(writer) = writer {
                writer.wake();
            }
            Poll::Ready(Ok(bytes))
        }))
    }
}

impl Drop for InputReader {
    fn drop(&mut self) {
        let mut state = self.0.lock();
        state.reader_gone = true;
        let writer = state.writer.take();
        drop(state);
        if let Some(writer) = writer {
            writer.wake();
        }
    }
}

impl InputWriter {
    /// Accepts as many bytes as fit, returning zero when full.
    pub fn write(&self, bytes: &[u8]) -> Result<usize, HostError> {
        let mut state = self.0.lock();
        state.check_reader()?;
        if state.closed {
            return Err(HostError::new(
                HostErrorKind::InvalidOperation,
                "the input pipe is closed",
            ));
        }
        let n = bytes.len().min(self.0.limit - state.bytes.len());
        if n != 0 {
            state.bytes.extend(&bytes[..n]);
            let reader = state.reader.take();
            drop(state);
            if let Some(reader) = reader {
                reader.wake();
            }
        }
        Ok(n)
    }

    /// Waits until a write can make progress or report closure.
    /// Only one waiter is supported.
    pub fn poll_space(&self, cx: &mut Context<'_>) -> Poll<Result<(), HostError>> {
        let waker = cx.waker().clone();
        let mut state = self.0.lock();
        state.check_reader()?;
        if state.closed || state.bytes.len() < self.0.limit {
            return Poll::Ready(Ok(()));
        }
        let previous = state.writer.replace(waker);
        drop(state);
        drop(previous);
        Poll::Pending
    }

    /// Signals EOF after all buffered bytes have been read.
    pub fn close(&self) {
        let mut state = self.0.lock();
        if state.closed {
            return;
        }
        state.closed = true;
        let reader = state.reader.take();
        let writer = state.writer.take();
        drop(state);
        for waker in reader.into_iter().chain(writer) {
            waker.wake();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::task::Wake;

    #[derive(Default)]
    struct Counter(AtomicUsize);

    impl Wake for Counter {
        fn wake(self: Arc<Self>) {
            self.0.fetch_add(1, Ordering::Relaxed);
        }
    }

    fn read_now(reader: &InputReader, max: usize, expected: &[u8]) {
        let mut cx = Context::from_waker(Waker::noop());
        assert_eq!(
            reader.read(max).as_mut().poll(&mut cx),
            Poll::Ready(Ok(expected.to_vec()))
        );
    }

    #[test]
    fn writing_wakes_an_empty_read() {
        // An empty write supplies no data and must leave the read waiting.
        let (writer, reader) = InputPipe::new(4);
        let count = Arc::new(Counter::default());
        let waker = Waker::from(count.clone());
        let mut cx = Context::from_waker(&waker);
        let mut read = reader.read(4);
        assert!(read.as_mut().poll(&mut cx).is_pending());
        assert_eq!(writer.write(b""), Ok(0));
        assert_eq!(count.0.load(Ordering::Relaxed), 0);
        assert_eq!(writer.write(b"ab"), Ok(2));
        assert_eq!(count.0.load(Ordering::Relaxed), 1);
        assert_eq!(read.as_mut().poll(&mut cx), Poll::Ready(Ok(b"ab".to_vec())));
    }

    #[test]
    fn read_spans_writes_up_to_max() {
        // Write boundaries do not split the byte stream.
        let (writer, reader) = InputPipe::new(4);
        assert_eq!(writer.write(b"ab"), Ok(2));
        assert_eq!(writer.write(b"c\n"), Ok(2));
        read_now(&reader, 3, b"abc");
        read_now(&reader, 3, b"\n");
    }

    #[test]
    fn reading_wakes_a_full_writer() {
        // The caller retries only the suffix that did not fit.
        let (writer, reader) = InputPipe::new(4);
        let count = Arc::new(Counter::default());
        let waker = Waker::from(count.clone());
        let mut cx = Context::from_waker(&waker);
        assert_eq!(writer.write(b"abcdef"), Ok(4));
        assert_eq!(writer.write(b"ef"), Ok(0));
        assert!(writer.poll_space(&mut cx).is_pending());
        read_now(&reader, 2, b"ab");
        assert_eq!(count.0.load(Ordering::Relaxed), 1);
        assert_eq!(writer.poll_space(&mut cx), Poll::Ready(Ok(())));
        assert_eq!(writer.write(b"ef"), Ok(2));
        read_now(&reader, 4, b"cdef");
    }

    #[test]
    fn close_preserves_buffered_bytes_before_eof() {
        // Closing never discards unread input.
        let (writer, reader) = InputPipe::new(4);
        assert_eq!(writer.write(b"ab"), Ok(2));
        writer.close();
        read_now(&reader, 4, b"ab");
        read_now(&reader, 4, b"");
    }

    #[test]
    fn close_wakes_an_empty_read_once() {
        // With no data left, closure alone completes the pending read.
        let (writer, reader) = InputPipe::new(1);
        let count = Arc::new(Counter::default());
        let waker = Waker::from(count.clone());
        let mut cx = Context::from_waker(&waker);
        let mut read = reader.read(1);
        assert!(read.as_mut().poll(&mut cx).is_pending());
        writer.close();
        writer.close();
        assert_eq!(count.0.load(Ordering::Relaxed), 1);
        assert_eq!(read.as_mut().poll(&mut cx), Poll::Ready(Ok(vec![])));
    }

    #[test]
    fn zero_limit_buffers_one_byte() {
        // A zero limit still lets the writer make progress.
        let (writer, _reader) = InputPipe::new(0);
        assert_eq!(writer.write(b"ab"), Ok(1));
    }

    #[test]
    fn close_wakes_a_writer_waiting_for_space() {
        // Even a full pipe stops waiting for space when closed.
        let (writer, _reader) = InputPipe::new(1);
        let count = Arc::new(Counter::default());
        let waker = Waker::from(count.clone());
        let mut cx = Context::from_waker(&waker);
        assert_eq!(writer.write(b"a"), Ok(1));
        assert!(writer.poll_space(&mut cx).is_pending());
        writer.close();
        assert_eq!(count.0.load(Ordering::Relaxed), 1);
        assert_eq!(writer.poll_space(&mut cx), Poll::Ready(Ok(())));
    }

    #[test]
    fn closed_pipe_reports_error_on_write() {
        // Closing rejects further writes even when there is space.
        let (writer, _reader) = InputPipe::new(1);
        writer.close();
        assert_eq!(
            writer.write(b"x"),
            Err(HostError::new(
                HostErrorKind::InvalidOperation,
                "the input pipe is closed"
            ))
        );
    }

    #[test]
    fn dropping_reader_breaks_the_pipe() {
        // A waiting writer must learn that no reader remains.
        let (writer, reader) = InputPipe::new(1);
        let count = Arc::new(Counter::default());
        let waker = Waker::from(count.clone());
        let mut cx = Context::from_waker(&waker);
        assert_eq!(writer.write(b"a"), Ok(1));
        assert!(writer.poll_space(&mut cx).is_pending());
        drop(reader);
        assert_eq!(count.0.load(Ordering::Relaxed), 1);
        let error = HostError::new(
            HostErrorKind::BrokenPipe,
            "the reader of the input pipe is gone",
        );
        assert_eq!(writer.write(b"x"), Err(error.clone()));
        assert_eq!(writer.poll_space(&mut cx), Poll::Ready(Err(error)));
    }

    #[test]
    fn replacing_waiters_drops_them_outside_the_lock() {
        // Dropping the last waker may reenter the pipe. Probe without blocking.
        struct Probe(Arc<Pipe>);
        impl Wake for Probe {
            fn wake(self: Arc<Self>) {
                panic!("replaced waiter must not be woken")
            }
        }
        impl Drop for Probe {
            fn drop(&mut self) {
                assert!(self.0.state.try_lock().is_ok());
            }
        }

        let (writer, reader) = InputPipe::new(1);
        let mut read = reader.read(1);
        let mut cx = Context::from_waker(Waker::noop());
        let probe = || Waker::from(Arc::new(Probe(writer.0.clone())));
        assert!(
            read.as_mut()
                .poll(&mut Context::from_waker(&probe()))
                .is_pending()
        );
        assert!(read.as_mut().poll(&mut cx).is_pending());
        assert_eq!(writer.write(b"x"), Ok(1));
        assert!(
            writer
                .poll_space(&mut Context::from_waker(&probe()))
                .is_pending()
        );
        assert!(writer.poll_space(&mut cx).is_pending());
    }
}
