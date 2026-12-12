use super::{Event, IoBackend, Notifier, PollHandle, Source, Watch, select_timeout};
use mio::unix::pipe::{self, Receiver, Sender};
use std::io::{self, Read, Write};
use std::os::fd::{AsRawFd, RawFd};
use std::ptr;
use std::sync::Arc;
use std::time::Duration;

pub(super) type Handle = RawFd;

struct WakePipe {
    sender: Sender,
    receiver: Receiver,
}

pub(super) struct Selector {
    wake: Arc<WakePipe>,
    kind: IoBackend,
    poll_fds: Vec<libc::pollfd>,
}

impl Selector {
    pub(super) fn new(kind: IoBackend) -> io::Result<Self> {
        let (sender, receiver) = pipe::new()?;
        if kind == IoBackend::Select {
            validate_select_fd(receiver.as_raw_fd())?;
        }
        Ok(Self {
            wake: Arc::new(WakePipe { sender, receiver }),
            kind,
            poll_fds: Vec::new(),
        })
    }

    pub(super) fn handle(&self, source: &dyn Source) -> io::Result<Handle> {
        let fd = source.as_raw_fd();
        if self.kind == IoBackend::Select {
            validate_select_fd(fd)?;
        }
        Ok(fd)
    }

    pub(super) fn notifier(&self) -> Notifier {
        // A notifier can outlive the reactor. Keep the reader open to avoid SIGPIPE.
        let wake = Arc::clone(&self.wake);
        Box::new(move || {
            let _ = (&wake.sender).write_all(&[1]);
        })
    }

    pub(super) fn wait(
        &mut self,
        limit: Option<Duration>,
        watches: &[Watch],
        ready: &mut dyn FnMut(Event),
    ) -> io::Result<()> {
        let wake_fd = self.wake.receiver.as_raw_fd();
        let result = if self.kind == IoBackend::Select {
            wait_select(wake_fd, limit, watches, ready)
        } else {
            wait_poll(wake_fd, limit, watches, ready, &mut self.poll_fds)
        };
        match result {
            Ok(true) => {
                // Drain a bounded batch so a continuous stream of notifications cannot
                // hold up the reactor. Any remaining bytes keep the reader ready.
                let _ = (&self.wake.receiver).read(&mut [0; 4096]);
                Ok(())
            }
            Ok(false) => Ok(()),
            Err(e) if e.kind() == io::ErrorKind::Interrupted => Ok(()),
            Err(e) => Err(e),
        }
    }
}

/// The descriptor of a handle a set of `kind` waits on.
pub(super) fn raw_handle(kind: IoBackend, handle: PollHandle) -> io::Result<Handle> {
    let PollHandle::Fd(fd) = handle else {
        return Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "the handle is not a file descriptor",
        ));
    };
    if kind == IoBackend::Select {
        validate_select_fd(fd)?;
    }
    Ok(fd)
}

fn validate_select_fd(fd: Handle) -> io::Result<()> {
    if (0..libc::FD_SETSIZE as Handle).contains(&fd) {
        Ok(())
    } else {
        Err(io::Error::other(format!(
            "the handle number {fd} is too large for select"
        )))
    }
}

fn wait_poll(
    wake_fd: Handle,
    limit: Option<Duration>,
    watches: &[Watch],
    ready: &mut dyn FnMut(Event),
    fds: &mut Vec<libc::pollfd>,
) -> io::Result<bool> {
    fds.clear();
    fds.push(libc::pollfd {
        fd: wake_fd,
        events: libc::POLLIN,
        revents: 0,
    });
    fds.extend(watches.iter().map(|watch| libc::pollfd {
        fd: watch.handle,
        events: (if watch.read { libc::POLLIN } else { 0 })
            | (if watch.write { libc::POLLOUT } else { 0 }),
        revents: 0,
    }));
    let timeout = limit.map_or(-1, |d| {
        d.as_nanos().div_ceil(1_000_000).min(i32::MAX as u128) as i32
    });
    let count =
        libc::nfds_t::try_from(fds.len()).map_err(|_| io::Error::other("too many poll handles"))?;
    // SAFETY: fds contains count initialized entries and the registered handles stay open.
    let result = unsafe { libc::poll(fds.as_mut_ptr(), count, timeout) };
    if result < 0 {
        return Err(io::Error::last_os_error());
    }
    const ERROR: libc::c_short = libc::POLLERR | libc::POLLHUP | libc::POLLNVAL;
    for (watch, fd) in watches.iter().zip(&fds[1..]) {
        let readable = watch.read && fd.revents & (libc::POLLIN | ERROR) != 0;
        let writable = watch.write && fd.revents & (libc::POLLOUT | ERROR) != 0;
        if readable || writable {
            ready(Event {
                token: watch.token,
                readable,
                writable,
            });
        }
    }
    Ok(fds[0].revents & libc::POLLIN != 0)
}

fn wait_select(
    wake_fd: Handle,
    limit: Option<Duration>,
    watches: &[Watch],
    ready: &mut dyn FnMut(Event),
) -> io::Result<bool> {
    // SAFETY: fd_set is a bitset. Every fd passed to the macros was checked at registration
    // (or at creation for the wake pipe), so the macro indices are in bounds.
    unsafe {
        let mut read = std::mem::zeroed::<libc::fd_set>();
        let mut write = std::mem::zeroed::<libc::fd_set>();
        libc::FD_SET(wake_fd, &mut read);
        let mut max_fd = wake_fd;
        for watch in watches {
            max_fd = max_fd.max(watch.handle);
            if watch.read {
                libc::FD_SET(watch.handle, &mut read);
            }
            if watch.write {
                libc::FD_SET(watch.handle, &mut write);
            }
        }
        // `time_t` and `suseconds_t` are deprecated in `libc` for musl (they will become 64-bit
        // there); the casts stay right for either width
        #[allow(deprecated)]
        let mut timeout = limit.map(|d| {
            let (secs, micros) = select_timeout(d, libc::time_t::MAX as u128);
            libc::timeval {
                tv_sec: secs as libc::time_t,
                tv_usec: micros as libc::suseconds_t,
            }
        });
        // select may update the sets and timeout in place.
        if libc::select(
            max_fd + 1,
            &mut read,
            &mut write,
            ptr::null_mut(),
            timeout.as_mut().map_or(ptr::null_mut(), ptr::from_mut),
        ) < 0
        {
            return Err(io::Error::last_os_error());
        }
        for watch in watches {
            let readable = watch.read && libc::FD_ISSET(watch.handle, &read);
            let writable = watch.write && libc::FD_ISSET(watch.handle, &write);
            if readable || writable {
                ready(Event {
                    token: watch.token,
                    readable,
                    writable,
                });
            }
        }
        Ok(libc::FD_ISSET(wake_fd, &read))
    }
}
