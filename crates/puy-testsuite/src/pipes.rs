//! Named pipes and FIFOs in memory for the runner's `Process` (`test-pipes`;
//! `docs/design/testing.md` 3.2), with the same results on every machine.
//!
//! - Named pipes are streams of the [`Loopback`]'s Unix namespace: `/run/puy` is the directory
//!   of the Unix namespace, and `test-pipes=windows` gives the Windows one (`\\.\pipe\…`).
//!   No instance is ever busy.
//! - A FIFO is a path made by [`TestPipes::fifo_create`] with one buffer that every end open on
//!   it shares (Windows has none). A writer opens once a reader has it open; a reader's open
//!   completes once a writer has written. A reader sees the end of the stream once the
//!   buffer is empty and every writer has closed; a write with no reader fails with
//!   `BrokenPipe`.

use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::future::poll_fn;
use std::rc::Rc;
use std::task::{Context, Poll, Waker};

use puy_host::{
    ByteStream, HostError, HostErrorKind, HostFuture, NamedPipeListener, PipeNamespace, PollSource,
    UnixListener, ready,
};

use crate::loopback::Loopback;

/// The directory of the Unix namespace.
pub const PIPE_DIRECTORY: &str = "/run/puy";

/// The named pipes and FIFOs of one host.
pub struct TestPipes {
    net: Rc<RefCell<Loopback>>,
    windows: bool,
    fifos: HashMap<String, Rc<RefCell<Fifo>>>,
}

impl TestPipes {
    /// Named pipes on `net`, in the Windows namespace if `windows`.
    pub fn new(net: Rc<RefCell<Loopback>>, windows: bool) -> Self {
        Self {
            net,
            windows,
            fifos: HashMap::new(),
        }
    }

    pub fn named_pipe_namespace(&self) -> PipeNamespace {
        if self.windows {
            PipeNamespace::Windows
        } else {
            PipeNamespace::Directory(PIPE_DIRECTORY.to_owned())
        }
    }

    pub fn named_pipe_connect(&self, path: &str) -> HostFuture<Option<Box<dyn ByteStream>>> {
        let connect = self.net.borrow().unix_connect(path);
        Box::pin(async move { Ok(Some(connect.await? as Box<dyn ByteStream>)) })
    }

    pub fn named_pipe_listen(&self, path: &str) -> Result<Box<dyn NamedPipeListener>, HostError> {
        let listener = Loopback::unix_listen(&self.net, path, u32::MAX)?;
        Ok(Box::new(TestPipeListener(listener)))
    }

    pub fn fifo_create(&mut self, path: &str) -> Result<(), HostError> {
        self.check_fifos()?;
        if self.fifos.contains_key(path) {
            return Err(HostError::new(
                HostErrorKind::AlreadyExists,
                "already exists",
            ));
        }
        self.fifos.insert(path.to_owned(), Rc::default());
        Ok(())
    }

    pub fn fifo_open_reader(&self, path: &str) -> HostFuture<Box<dyn ByteStream>> {
        let fifo = match self.fifo(path) {
            Ok(fifo) => fifo,
            Err(err) => return ready(Err(err)),
        };
        let reader = FifoReader::new(fifo);
        let mut reader = Some(reader);
        Box::pin(poll_fn(move |cx: &mut Context<'_>| {
            let end = reader.as_ref().expect("polled after completion");
            let mut fifo = end.fifo.borrow_mut();
            if fifo.data.is_empty() {
                fifo.readers_waiting.push(cx.waker().clone());
                return Poll::Pending;
            }
            drop(fifo);
            let end = reader.take().expect("polled after completion");
            Poll::Ready(Ok(Box::new(end) as Box<dyn ByteStream>))
        }))
    }

    pub fn fifo_open_writer(&self, path: &str) -> Result<Option<Box<dyn ByteStream>>, HostError> {
        let fifo = self.fifo(path)?;
        if fifo.borrow().readers == 0 {
            return Ok(None);
        }
        fifo.borrow_mut().writers += 1;
        Ok(Some(Box::new(FifoWriter(fifo))))
    }

    fn check_fifos(&self) -> Result<(), HostError> {
        if self.windows {
            return Err(HostError::unsupported(
                "FIFOs are not available on this host",
            ));
        }
        Ok(())
    }

    fn fifo(&self, path: &str) -> Result<Rc<RefCell<Fifo>>, HostError> {
        self.check_fifos()?;
        self.fifos
            .get(path)
            .cloned()
            .ok_or_else(|| HostError::new(HostErrorKind::NotFound, "file not found"))
    }
}

struct TestPipeListener(Box<dyn UnixListener>);

impl NamedPipeListener for TestPipeListener {
    fn poll_source(&self) -> Option<Rc<dyn PollSource>> {
        self.0.poll_source()
    }

    fn accept(&mut self) -> HostFuture<Box<dyn ByteStream>> {
        let accept = self.0.accept();
        Box::pin(async move { Ok(accept.await? as Box<dyn ByteStream>) })
    }
}

/// The buffer of a FIFO and the ends open on it.
#[derive(Default)]
struct Fifo {
    data: VecDeque<u8>,
    readers: usize,
    writers: usize,
    readers_waiting: Vec<Waker>,
}

impl Fifo {
    fn wake_readers(&mut self) {
        for waker in self.readers_waiting.drain(..) {
            waker.wake();
        }
    }
}

struct FifoReader {
    fifo: Rc<RefCell<Fifo>>,
}

impl FifoReader {
    fn new(fifo: Rc<RefCell<Fifo>>) -> Self {
        fifo.borrow_mut().readers += 1;
        Self { fifo }
    }
}

impl Drop for FifoReader {
    fn drop(&mut self) {
        let mut fifo = self.fifo.borrow_mut();
        fifo.readers -= 1;
        if fifo.readers == 0 {
            // The kernel drops what no reader is left to read.
            fifo.data.clear();
        }
    }
}

impl ByteStream for FifoReader {
    fn read(&mut self, max: usize) -> HostFuture<Vec<u8>> {
        let fifo = Rc::clone(&self.fifo);
        Box::pin(poll_fn(move |cx: &mut Context<'_>| {
            let mut fifo = fifo.borrow_mut();
            if !fifo.data.is_empty() {
                let count = max.min(fifo.data.len());
                return Poll::Ready(Ok(fifo.data.drain(..count).collect()));
            }
            if fifo.writers == 0 {
                return Poll::Ready(Ok(Vec::new()));
            }
            fifo.readers_waiting.push(cx.waker().clone());
            Poll::Pending
        }))
    }

    fn write(&mut self, _bytes: &[u8]) -> HostFuture<()> {
        ready(Err(HostError::unsupported(
            "the read end of a pipe cannot be written",
        )))
    }
}

struct FifoWriter(Rc<RefCell<Fifo>>);

impl Drop for FifoWriter {
    fn drop(&mut self) {
        let mut fifo = self.0.borrow_mut();
        fifo.writers -= 1;
        fifo.wake_readers();
    }
}

impl ByteStream for FifoWriter {
    fn read(&mut self, _max: usize) -> HostFuture<Vec<u8>> {
        ready(Err(HostError::unsupported(
            "the write end of a pipe cannot be read",
        )))
    }

    fn write(&mut self, bytes: &[u8]) -> HostFuture<()> {
        let mut fifo = self.0.borrow_mut();
        if fifo.readers == 0 {
            return ready(Err(HostError::new(
                HostErrorKind::BrokenPipe,
                "broken pipe",
            )));
        }
        fifo.data.extend(bytes);
        fifo.wake_readers();
        ready(Ok(()))
    }
}
