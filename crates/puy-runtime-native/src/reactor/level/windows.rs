use super::{Event, Interest, IoBackend, Notifier, PollHandle, Source, Watch, select_timeout};
use std::io;
use std::net::{Ipv4Addr, SocketAddr, UdpSocket};
use std::os::windows::io::AsRawSocket;
use std::ptr;
use std::sync::Arc;
use std::time::Duration;
use windows_sys::Win32::Networking::WinSock::{
    FD_SET, FD_SETSIZE, SOCKET, TIMEVAL, WSAGetLastError, select,
};

pub(super) type Handle = SOCKET;

const CAPACITY_ERROR: &str = "too many sockets for select on Windows";

pub(super) fn check_capacity(
    interest: Interest,
    other_interests: impl Iterator<Item = Interest>,
) -> io::Result<()> {
    // The wake socket reserves one read slot. The write and exception sets use the same slots.
    let mut reads = 1 + u32::from(interest.is_readable());
    let mut writes = u32::from(interest.is_writable());
    for other in other_interests {
        reads += u32::from(other.is_readable());
        writes += u32::from(other.is_writable());
    }
    if reads > FD_SETSIZE || writes > FD_SETSIZE {
        return Err(io::Error::other(CAPACITY_ERROR));
    }
    Ok(())
}

pub(super) struct Selector {
    wake: Arc<UdpSocket>,
    address: SocketAddr,
}

impl Selector {
    pub(super) fn new(_kind: IoBackend) -> io::Result<Self> {
        let wake = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0))?;
        wake.set_nonblocking(true)?;
        let address = wake.local_addr()?;
        Ok(Self {
            wake: Arc::new(wake),
            address,
        })
    }

    pub(super) fn handle(&self, source: &dyn Source) -> io::Result<Handle> {
        let socket = source.socket().ok_or_else(only_sockets)?;
        Ok(socket as SOCKET)
    }

    pub(super) fn notifier(&self) -> Notifier {
        let wake = Arc::clone(&self.wake);
        let address = self.address;
        Box::new(move || {
            let _ = wake.send_to(&[1], address);
        })
    }

    pub(super) fn wait(
        &mut self,
        limit: Option<Duration>,
        watches: &[Watch],
        ready: &mut dyn FnMut(Event),
    ) -> io::Result<()> {
        let wake_socket = self.wake.as_raw_socket() as SOCKET;
        let mut read = FD_SET::default();
        let mut write = FD_SET::default();
        let mut except = FD_SET::default();
        insert(&mut read, wake_socket)?;
        for watch in watches {
            if watch.read {
                insert(&mut read, watch.handle)?;
            }
            if watch.write {
                insert(&mut write, watch.handle)?;
                // Winsock reports failed nonblocking connects in the exception set.
                insert(&mut except, watch.handle)?;
            }
        }
        let timeout = limit.map(|d| {
            let (secs, micros) = select_timeout(d, i32::MAX as u128);
            TIMEVAL {
                tv_sec: secs as i32,
                tv_usec: micros as i32,
            }
        });
        // SAFETY: The sets and timeout have the Winsock layout and live through the call.
        // Only live sockets are inserted, and the wake socket keeps the read set nonempty.
        let result = unsafe {
            select(
                0,
                &mut read,
                &mut write,
                &mut except,
                timeout.as_ref().map_or(ptr::null(), ptr::from_ref),
            )
        };
        if result < 0 {
            // SAFETY: Read the calling thread's Winsock error from the failed call above.
            let error = io::Error::from_raw_os_error(unsafe { WSAGetLastError() });
            return if error.kind() == io::ErrorKind::Interrupted {
                Ok(())
            } else {
                Err(error)
            };
        }
        if contains(&read, wake_socket) {
            // Leave any excess datagrams queued to wake the next wait.
            let mut byte = [0];
            for _ in 0..64 {
                if self.wake.recv_from(&mut byte).is_err() {
                    break;
                }
            }
        }
        for watch in watches {
            let readable = watch.read && contains(&read, watch.handle);
            let writable =
                watch.write && (contains(&write, watch.handle) || contains(&except, watch.handle));
            if readable || writable {
                ready(Event {
                    token: watch.token,
                    readable,
                    writable,
                });
            }
        }
        Ok(())
    }
}

fn only_sockets() -> io::Error {
    io::Error::new(
        io::ErrorKind::Unsupported,
        "select on Windows supports only sockets",
    )
}

/// The socket of a handle a set of select waits on.
pub(super) fn raw_handle(_kind: IoBackend, handle: PollHandle) -> io::Result<Handle> {
    match handle {
        PollHandle::Socket(socket) => Ok(socket as SOCKET),
        _ => Err(only_sockets()),
    }
}

fn insert(set: &mut FD_SET, socket: SOCKET) -> io::Result<()> {
    let slot = set
        .fd_array
        .get_mut(set.fd_count as usize)
        .ok_or_else(|| io::Error::other(CAPACITY_ERROR))?;
    *slot = socket;
    set.fd_count += 1;
    Ok(())
}

fn contains(set: &FD_SET, socket: SOCKET) -> bool {
    set.fd_array[..set.fd_count as usize].contains(&socket)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::IoBackendSetting;
    use crate::reactor::Reactor;
    use std::task::{Context, Poll, Waker};

    fn socket() -> mio::net::UdpSocket {
        mio::net::UdpSocket::bind((Ipv4Addr::LOCALHOST, 0).into()).unwrap()
    }

    fn assert_capacity_error<T>(result: io::Result<T>) {
        let error = result
            .err()
            .expect("the registration would exceed FD_SETSIZE");
        let error = puy_host::HostError::from_io(&error);
        assert_eq!(error.kind, puy_host::HostErrorKind::Other);
        assert_eq!(error.message, "too many sockets for select on Windows");
    }

    // Fill both Winsock sets at once, including a socket that occupies a slot in each set.
    #[test]
    fn select_registration_capacity_is_per_direction() {
        let reactor = Reactor::with_backend(IoBackendSetting::Backend(IoBackend::Select)).unwrap();
        let cx = Context::from_waker(Waker::noop());
        let mut registrations = Vec::new();
        for (count, interest) in [
            (62, Interest::READABLE),
            (63, Interest::WRITABLE),
            (1, Interest::READABLE | Interest::WRITABLE),
        ] {
            for _ in 0..count {
                let registration = reactor.register(socket(), interest).unwrap();
                assert_eq!(registration.poll_ready(&cx, interest), Poll::Pending);
                registrations.push(registration);
            }
        }
        assert_capacity_error(reactor.register(socket(), Interest::READABLE));
        assert_capacity_error(reactor.register(socket(), Interest::WRITABLE));
        reactor.wait(Some(Duration::from_secs(5))).unwrap();
        let both = registrations.last().unwrap();
        assert_eq!(both.poll_ready(&cx, Interest::WRITABLE), Poll::Ready(()));
    }

    // A refused direction change preserves the old interest, and dropping a reader frees a slot.
    #[test]
    fn select_refused_reregistration_keeps_previous_interest() {
        let reactor = Reactor::with_backend(IoBackendSetting::Backend(IoBackend::Select)).unwrap();
        let mut readers: Vec<_> = (0..63)
            .map(|_| reactor.register(socket(), Interest::READABLE).unwrap())
            .collect();
        let mut writer = reactor.register(socket(), Interest::WRITABLE).unwrap();
        let cx = Context::from_waker(Waker::noop());

        assert_capacity_error(writer.reregister(Interest::READABLE));
        assert_eq!(writer.poll_ready(&cx, Interest::WRITABLE), Poll::Pending);
        reactor.wait(Some(Duration::from_secs(5))).unwrap();
        assert_eq!(writer.poll_ready(&cx, Interest::WRITABLE), Poll::Ready(()));

        drop(readers.pop());
        // The refused change must not occupy the newly available read slot.
        let reader = reactor.register(socket(), Interest::READABLE).unwrap();
        drop(reader);
        writer.reregister(Interest::READABLE).unwrap();
        assert_eq!(writer.poll_ready(&cx, Interest::READABLE), Poll::Pending);
    }
}
