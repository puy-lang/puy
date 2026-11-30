use super::{Backend, Event, Interest, Notifier, Source, Token, WaitState};
use puy_host::{IoBackend, PollHandle, Readiness};
use std::collections::HashMap;
use std::io;
use std::time::Duration;

#[cfg(unix)]
mod unix;
#[cfg(unix)]
use unix as platform;
#[cfg(windows)]
mod windows;
#[cfg(windows)]
use windows as platform;

struct Watch {
    handle: platform::Handle,
    token: Token,
    read: bool,
    write: bool,
}

struct Registered {
    handle: platform::Handle,
    // Windows reserves fd_set slots for the registered directions before a wait starts.
    #[cfg(windows)]
    interest: Interest,
}

pub(super) struct Level {
    selector: platform::Selector,
    handles: HashMap<Token, Registered>,
    watches: Vec<Watch>,
}

impl Level {
    pub(super) fn new(kind: IoBackend) -> io::Result<Self> {
        Ok(Self {
            selector: platform::Selector::new(kind)?,
            handles: HashMap::new(),
            watches: Vec::new(),
        })
    }

    #[cfg(windows)]
    fn check_capacity(&self, token: Token, interest: Interest) -> io::Result<()> {
        let other_interests = self
            .handles
            .iter()
            .filter(|(registered_token, _)| **registered_token != token)
            .map(|(_, registered)| registered.interest);
        windows::check_capacity(interest, other_interests)
    }
}

impl Backend for Level {
    fn register(
        &mut self,
        source: &mut dyn Source,
        token: Token,
        interest: Interest,
    ) -> io::Result<()> {
        let handle = self.selector.handle(source)?;
        #[cfg(windows)]
        self.check_capacity(token, interest)?;
        #[cfg(not(windows))]
        let _ = interest;
        self.handles.insert(
            token,
            Registered {
                handle,
                #[cfg(windows)]
                interest,
            },
        );
        Ok(())
    }

    fn reregister(
        &mut self,
        _source: &mut dyn Source,
        token: Token,
        interest: Interest,
    ) -> io::Result<()> {
        #[cfg(windows)]
        {
            self.check_capacity(token, interest)?;
            let registered = self
                .handles
                .get_mut(&token)
                .expect("the registration owns its handle");
            registered.interest = interest;
        }
        #[cfg(not(windows))]
        let _ = (token, interest);
        // The reactor updates the interest and discards waiters for removed directions.
        Ok(())
    }

    fn deregister(&mut self, _source: &mut dyn Source, token: Token) -> io::Result<()> {
        self.handles.remove(&token);
        Ok(())
    }

    fn wait(&mut self, limit: Option<Duration>, state: &mut WaitState<'_>) -> io::Result<()> {
        self.watches.clear();
        self.watches
            .extend(self.handles.iter().filter_map(|(&token, registered)| {
                let entry = state
                    .readiness
                    .get(&token)
                    .expect("every registered handle has a readiness entry");
                let read = entry.read.waited();
                let write = entry.write.waited();
                // A level-triggered selector would keep returning any idle ready direction.
                (read || write).then_some(Watch {
                    handle: registered.handle,
                    token,
                    read,
                    write,
                })
            }));
        self.selector
            .wait(limit, &self.watches, &mut |event| state.signal(event))
    }

    fn notifier(&self) -> Notifier {
        self.selector.notifier()
    }
}

/// The handles of a set made for one wait of a `TPoll` with the poll or select backend
/// (`docs/design/net.md` 9.3), checked as the reactor checks its registrations.
fn watches(kind: IoBackend, entries: &[(PollHandle, Readiness)]) -> io::Result<Vec<Watch>> {
    #[cfg(windows)]
    {
        let interests: Vec<_> = entries
            .iter()
            .filter_map(|(_, wanted)| interest(*wanted))
            .collect();
        if let Some((first, others)) = interests.split_first() {
            windows::check_capacity(*first, others.iter().copied())?;
        }
    }
    entries
        .iter()
        .enumerate()
        .map(|(index, (handle, wanted))| {
            Ok(Watch {
                handle: platform::raw_handle(kind, *handle)?,
                token: Token(index),
                read: wanted.read,
                write: wanted.write,
            })
        })
        .collect()
}

#[cfg(windows)]
fn interest(wanted: Readiness) -> Option<Interest> {
    match (wanted.read, wanted.write) {
        (true, true) => Some(Interest::READABLE | Interest::WRITABLE),
        (true, false) => Some(Interest::READABLE),
        (false, true) => Some(Interest::WRITABLE),
        (false, false) => None,
    }
}

/// Whether a set of `kind` (poll or select) can wait on `entries` (none without a direction).
pub(crate) fn check(kind: IoBackend, entries: &[(PollHandle, Readiness)]) -> io::Result<()> {
    watches(kind, entries).map(drop)
}

/// A set of the poll or select backend made for one wait of a `TPoll`.
pub(crate) struct OneWait {
    selector: platform::Selector,
    watches: Vec<Watch>,
}

impl OneWait {
    pub(crate) fn new(kind: IoBackend, entries: &[(PollHandle, Readiness)]) -> io::Result<Self> {
        Ok(Self {
            watches: watches(kind, entries)?,
            selector: platform::Selector::new(kind)?,
        })
    }

    /// Wakes the wait from another thread.
    pub(crate) fn notifier(&self) -> Notifier {
        self.selector.notifier()
    }

    /// Waits until a handle may be ready or the notifier is called; the caller asks the OS again.
    pub(crate) fn wait(mut self) -> io::Result<()> {
        self.selector.wait(None, &self.watches, &mut drop)
    }
}

fn select_timeout(limit: Duration, max_seconds: u128) -> (u128, u128) {
    const MICROS_PER_SEC: u128 = 1_000_000;
    let micros = limit
        .as_nanos()
        .div_ceil(1_000)
        .min(max_seconds * MICROS_PER_SEC + MICROS_PER_SEC - 1);
    (micros / MICROS_PER_SEC, micros % MICROS_PER_SEC)
}
