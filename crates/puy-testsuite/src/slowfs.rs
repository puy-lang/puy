//! A file system whose writes wait for the program (`// puy-test: test-fs=slow`;
//! `docs/design/testing.md` 3.2): what a write reads is read when it ends, as a thread of the
//! runtime reads it, so that a case can change the data while it is being written.
//!
//! A write made while the isolate has another task (the host's mark `inline` is off) waits
//! until the program creates a directory, which ends every write waiting. Everything else is done
//! at once by the file system inside.

use std::cell::RefCell;
use std::rc::Rc;
use std::task::{Poll, Waker};

use puy_host::{
    DirReader, File, FileLock, FileTimes, Fs, HostFuture, InlineHint, Metadata, OpenOptions,
    SeekFrom, SharedBytes,
};

/// How many times the writes waiting have been let go on, and who waits.
#[derive(Default)]
struct Gate {
    opened: u64,
    waiting: Vec<Waker>,
}

/// The file system `inner` with slow writes.
pub struct SlowFs {
    inner: Box<dyn Fs>,
    inline: InlineHint,
    gate: Rc<RefCell<Gate>>,
}

impl SlowFs {
    /// `inline` is the mark of the host set the file system goes into.
    pub fn new(inner: Box<dyn Fs>, inline: InlineHint) -> SlowFs {
        SlowFs {
            inner,
            inline,
            gate: Rc::default(),
        }
    }
}

struct SlowFile {
    inner: Rc<RefCell<Box<dyn File>>>,
    inline: InlineHint,
    gate: Rc<RefCell<Gate>>,
}

impl SlowFile {
    /// Hands `bytes` to the file inside once the gate opens.
    fn write_later(&self, bytes: Bytes) -> HostFuture<()> {
        let (inner, gate) = (Rc::clone(&self.inner), Rc::clone(&self.gate));
        let seen = gate.borrow().opened;
        Box::pin(async move {
            std::future::poll_fn(|cx| {
                let mut gate = gate.borrow_mut();
                if gate.opened > seen {
                    return Poll::Ready(());
                }
                gate.waiting.push(cx.waker().clone());
                Poll::Pending
            })
            .await;
            let written = match bytes {
                Bytes::Copied(b) => inner.borrow_mut().write(&b),
                Bytes::Shared(b) => inner.borrow_mut().write_shared(b),
            };
            written.await
        })
    }
}

/// What a write waiting holds.
enum Bytes {
    Copied(Vec<u8>),
    Shared(SharedBytes),
}

impl File for SlowFile {
    fn read(&mut self, max: usize) -> HostFuture<Vec<u8>> {
        self.inner.borrow_mut().read(max)
    }

    fn write(&mut self, bytes: &[u8]) -> HostFuture<()> {
        if self.inline.get() {
            return self.inner.borrow_mut().write(bytes);
        }
        self.write_later(Bytes::Copied(bytes.to_vec()))
    }

    fn write_shared(&mut self, bytes: SharedBytes) -> HostFuture<()> {
        if self.inline.get() {
            return self.write(&bytes);
        }
        self.write_later(Bytes::Shared(bytes))
    }

    fn seek(&mut self, pos: SeekFrom) -> HostFuture<u64> {
        self.inner.borrow_mut().seek(pos)
    }

    fn set_len(&mut self, len: u64) -> HostFuture<()> {
        self.inner.borrow_mut().set_len(len)
    }

    fn flush(&mut self) -> HostFuture<()> {
        self.inner.borrow_mut().flush()
    }

    fn sync(&mut self) -> HostFuture<()> {
        self.inner.borrow_mut().sync()
    }

    fn metadata(&mut self) -> HostFuture<Metadata> {
        self.inner.borrow_mut().metadata()
    }
}

impl Fs for SlowFs {
    fn open(&mut self, path: &str, options: OpenOptions) -> HostFuture<Box<dyn File>> {
        let opened = self.inner.open(path, options);
        let (inline, gate) = (self.inline.clone(), Rc::clone(&self.gate));
        Box::pin(async move {
            Ok(Box::new(SlowFile {
                inner: Rc::new(RefCell::new(opened.await?)),
                inline,
                gate,
            }) as Box<dyn File>)
        })
    }

    fn create_dir(&mut self, path: &str, recursive: bool) -> HostFuture<()> {
        let mut gate = self.gate.borrow_mut();
        gate.opened += 1;
        gate.waiting.drain(..).for_each(Waker::wake);
        self.inner.create_dir(path, recursive)
    }

    fn metadata(&mut self, path: &str, follow_links: bool) -> HostFuture<Metadata> {
        self.inner.metadata(path, follow_links)
    }

    fn read_dir(&mut self, path: &str) -> HostFuture<Box<dyn DirReader>> {
        self.inner.read_dir(path)
    }

    fn remove_dir(&mut self, path: &str) -> HostFuture<()> {
        self.inner.remove_dir(path)
    }

    fn remove_file(&mut self, path: &str) -> HostFuture<()> {
        self.inner.remove_file(path)
    }

    fn rename(&mut self, from: &str, to: &str) -> HostFuture<()> {
        self.inner.rename(from, to)
    }

    fn copy(&mut self, from: &str, to: &str) -> HostFuture<u64> {
        self.inner.copy(from, to)
    }

    fn set_times(&mut self, path: &str, times: FileTimes) -> HostFuture<()> {
        self.inner.set_times(path, times)
    }

    fn set_readonly(&mut self, path: &str, readonly: bool) -> HostFuture<()> {
        self.inner.set_readonly(path, readonly)
    }

    fn canonicalize(&mut self, path: &str) -> HostFuture<String> {
        self.inner.canonicalize(path)
    }

    fn read_link(&mut self, path: &str) -> HostFuture<String> {
        self.inner.read_link(path)
    }

    fn try_lock(&mut self, path: &str, shared: bool) -> HostFuture<Option<Box<dyn FileLock>>> {
        self.inner.try_lock(path, shared)
    }
}
