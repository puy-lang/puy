//! What `Puy.IO` and `Puy.IO.Poll` keep in Rust: the poll source of a handle (`TPollSource`)
//! and the set of sources a `TPoll` waits on (`docs/spec/stdlib/Puy.IO.Poll/README.md`).

#[puy_ext::pascal_module(unit = "Puy.IO.Native")]
pub mod native {
    use std::future::{Future, poll_fn};
    use std::rc::Rc;
    use std::task::{Context, Poll, Waker};

    use puy_ext::prelude::*;
    use puy_ext::{IoBackend, PollHandle, PollSource as HostPollSource, Readiness};

    /// The bit of `TPollEvent.Read` in a mask of events.
    const READ: i32 = 1;
    /// The bit of `TPollEvent.Write` in a mask of events.
    const WRITE: i32 = 2;

    /// What `TPoll` waits on for a handle: its readiness, without keeping it open.
    #[pascal_class(name = "TPollSource")]
    pub struct PollSource {
        source: Rc<dyn HostPollSource>,
        /// What the handle is, for the messages (`the TCP stream`).
        what: Rc<str>,
    }

    impl PollSource {
        /// The poll source of a host handle, or `ENotSupportedException` naming `what` when
        /// the host cannot wait for its readiness.
        pub fn of(source: Option<Rc<dyn HostPollSource>>, what: &str) -> Result<Self, PasError> {
            source.map(|source| Self { source, what: what.into() }).ok_or_else(|| {
                PasError::new(
                    "ENotSupportedException",
                    format!("{what} cannot be polled on this host"),
                )
            })
        }

        /// The same handle seen through a wrapper of its host source (a stream layered on
        /// another, such as `TTlsStream`, that closes on its own).
        pub fn wrap(&self, wrap: impl FnOnce(Rc<dyn HostPollSource>) -> Rc<dyn HostPollSource>) -> Self {
            Self { source: wrap(Rc::clone(&self.source)), what: Rc::clone(&self.what) }
        }
    }

    #[pascal_methods]
    impl PollSource {
        /// Whether the handle is closed.
        #[pascal_function(getter = "Closed")]
        pub fn is_closed(&self) -> bool {
            self.source.is_closed()
        }
    }

    /// A source of a `TPoll` with its events, and its OS handle when the set waits with a
    /// backend other than the reactor's.
    #[derive(Clone)]
    struct Entry {
        source: Rc<dyn HostPollSource>,
        wanted: Readiness,
        handle: Option<PollHandle>,
    }

    /// The sources of a `TPoll`, in the order they were added, each with its mask of events.
    /// `backend` is the backend other than the reactor's it waits with (`None`: the reactor's).
    #[pascal_class(name = "TPollSet")]
    #[derive(Default)]
    pub struct PollSet {
        entries: Vec<Entry>,
        backend: Option<IoBackend>,
    }

    /// The `IoBackend` of an ordinal of `TIOBackend` other than `Auto`.
    fn backend_of(ordinal: i32) -> Option<IoBackend> {
        [
            IoBackend::Epoll,
            IoBackend::Kqueue,
            IoBackend::Iocp,
            IoBackend::Poll,
            IoBackend::Select,
            IoBackend::Unavailable,
        ]
        .into_iter()
        .find(|&backend| backend as i32 == ordinal)
    }

    fn readiness(events: i32) -> Readiness {
        Readiness {
            read: events & READ != 0,
            write: events & WRITE != 0,
        }
    }

    fn mask(ready: Readiness) -> i32 {
        (if ready.read { READ } else { 0 }) | (if ready.write { WRITE } else { 0 })
    }

    #[pascal_methods]
    impl PollSet {
        #[pascal_constructor]
        pub fn new() -> Self {
            Self::default()
        }

        /// Waits with `backend` (an ordinal of `TIOBackend`, not the reactor's) from now on,
        /// or `ENotSupportedException` when this host cannot (`docs/design/net.md` 9.3).
        pub fn use_backend(&mut self, ctx: &mut CallCtx<'_>, backend: i32) -> Result<(), PasError> {
            let backend = backend_of(backend)
                .filter(|&backend| backend != IoBackend::Unavailable)
                .ok_or_else(|| PasError::argument(format!("TPoll.Create: no backend {backend}")))?;
            let unsupported = |reason: &str| {
                PasError::new(
                    "ENotSupportedException",
                    format!("TPoll.Create: the {} backend {reason}", backend.name()),
                )
            };
            let sets = ctx.host().poll_sets.as_deref()
                .ok_or_else(|| unsupported("is not available on this host"))?;
            sets.check_backend(backend).map_err(|err| unsupported(&err.message))?;
            self.backend = Some(backend);
            Ok(())
        }

        /// Adds a source with a mask of events.
        pub fn add(
            &mut self, ctx: &mut CallCtx<'_>, source: PasObj<PollSource>, events: i32,
        ) -> Result<(), PasError> {
            let source = source.borrow()?;
            let mut entry = Entry {
                source: Rc::clone(&source.source),
                wanted: readiness(events),
                handle: None,
            };
            if let Some(backend) = self.backend {
                entry.handle = Some(source.source.poll_handle().ok_or_else(|| {
                    PasError::new(
                        "ENotSupportedException",
                        format!("{} cannot be polled with the {} backend", source.what, backend.name()),
                    )
                })?);
            }
            if self.backend.is_none() {
                self.entries.push(entry);
                return Ok(());
            }
            let mut entries = self.entries.clone();
            entries.push(entry);
            self.check(ctx, &entries)?;
            self.entries = entries;
            Ok(())
        }

        /// Changes the mask of events of the source at `index`.
        pub fn modify(&mut self, ctx: &mut CallCtx<'_>, index: i32, events: i32) -> Result<(), PasError> {
            let at = self.index(index)?;
            if self.backend.is_none() {
                self.entries[at].wanted = readiness(events);
                return Ok(());
            }
            let mut entries = self.entries.clone();
            entries[at].wanted = readiness(events);
            self.check(ctx, &entries)?;
            self.entries = entries;
            Ok(())
        }

        /// Removes the source at `index`; the later ones move down.
        pub fn remove(&mut self, index: i32) -> Result<(), PasError> {
            let at = self.index(index)?;
            self.entries.remove(at);
            Ok(())
        }

        /// The ready events of each source, in order (0 for one not ready). With `block`, waits
        /// until one is ready; a source closed while waiting is ready with all its events.
        #[pascal_function(cancel = "drop", watch = false)]
        pub fn wait(
            &mut self, ctx: &mut CallCtx<'_>, block: bool,
        ) -> impl Future<Output = Result<Vec<i32>, PasError>> + 'static {
            let entries: Vec<_> = self
                .entries
                .iter()
                .map(|entry| (Rc::clone(&entry.source), entry.wanted))
                .collect();
            let other = self.backend.map(|backend| {
                ctx.host()
                    .poll_sets
                    .as_deref_mut()
                    .map(|sets| sets.wait(backend, entries.clone(), block))
            });
            async move {
                match other {
                    Some(Some(waiting)) => {
                        let ready = waiting.await.map_err(PasError::from)?;
                        Ok(ready.into_iter().map(mask).collect())
                    }
                    Some(None) => Err(PasError::new(
                        "ENotSupportedException",
                        "TPoll.Wait: the backend is not available on this host",
                    )),
                    None => reactor_wait(entries, block).await,
                }
            }
        }
    }

    impl PollSet {
        fn index(&self, index: i32) -> Result<usize, PasError> {
            usize::try_from(index)
                .ok()
                .filter(|&at| at < self.entries.len())
                .ok_or_else(|| out_of_range(index))
        }

        /// Whether the set of the backend other than the reactor's can wait on `entries`.
        fn check(&self, ctx: &mut CallCtx<'_>, entries: &[Entry]) -> Result<(), PasError> {
            let Some(backend) = self.backend else {
                return Ok(());
            };
            let handles: Vec<_> = entries
                .iter()
                .filter(|entry| !entry.wanted.is_empty())
                .filter_map(|entry| entry.handle.map(|handle| (handle, entry.wanted)))
                .collect();
            match ctx.host().poll_sets.as_deref() {
                Some(sets) => sets.check(backend, &handles).map_err(PasError::from),
                None => Ok(()),
            }
        }
    }

    /// Waits with the reactor's registrations of the sources (`docs/design/net.md` 9.3).
    fn reactor_wait(
        entries: Vec<(Rc<dyn HostPollSource>, Readiness)>, block: bool,
    ) -> impl Future<Output = Result<Vec<i32>, PasError>> {
        let mut closing = Closing { entries, waker: None };
        poll_fn(move |cx| {
            let mut any = false;
            let masks = closing
                .entries
                .iter()
                .map(|(source, wanted)| {
                    if wanted.is_empty() {
                        return 0;
                    }
                    let ready = if source.is_closed() {
                        *wanted
                    } else {
                        match source.poll_ready(cx, *wanted) {
                            Poll::Ready(ready) => ready.and(*wanted),
                            Poll::Pending => Readiness::NONE,
                        }
                    };
                    any |= !ready.is_empty();
                    mask(ready)
                })
                .collect();
            if any || !block {
                return Poll::Ready(Ok(masks));
            }
            // A source can close without its handle closing (a TLS stream over an open
            // socket); only its poll_closed wakes this wait then.
            if closing.watch(cx) {
                cx.waker().wake_by_ref();
            }
            Poll::Pending
        })
    }

    /// The waker a reactor wait left with its sources for their closing, taken back when the
    /// wait ends (`puy-runtime-native`'s `poll_set.rs` does the same for the other backends).
    struct Closing {
        entries: Vec<(Rc<dyn HostPollSource>, Readiness)>,
        waker: Option<Waker>,
    }

    impl Closing {
        /// Leaves the waker of `cx` with the sources; whether one closed meanwhile.
        fn watch(&mut self, cx: &mut Context<'_>) -> bool {
            if self.waker.as_ref().is_some_and(|old| old.will_wake(cx.waker())) {
                return false;
            }
            self.forget();
            self.waker = Some(cx.waker().clone());
            let mut closed = false;
            for (source, wanted) in &self.entries {
                if !wanted.is_empty() {
                    closed |= source.poll_closed(cx).is_ready();
                }
            }
            closed
        }

        fn forget(&mut self) {
            if let Some(waker) = self.waker.take() {
                for (source, _) in &self.entries {
                    source.forget_closed(&waker);
                }
            }
        }
    }

    impl Drop for Closing {
        fn drop(&mut self) {
            self.forget();
        }
    }

    fn out_of_range(index: i32) -> PasError {
        PasError::range_error(format!("poll entry {index} out of range"))
    }
}
