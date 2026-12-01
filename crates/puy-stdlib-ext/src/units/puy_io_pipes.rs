//! Native handles for the Pascal streams in `Puy.IO.Pipes`: anonymous pipes, named pipes
//! and FIFOs (`docs/spec/stdlib/Puy.IO.Pipes/README.md`).

#[puy_ext::pascal_module(unit = "Puy.IO.Pipes.Native")]
pub mod native {
    use std::cell::Cell;
    use std::future::Future;
    use std::rc::Rc;

    use puy_ext::prelude::*;
    use puy_ext::{ByteStream, HostError, HostErrorKind, NamedPipeListener, PipeNamespace};

    #[pascal_class(name = "TPollSource", unit = "Puy.IO.Native")]
    pub type PollSource = crate::puy_io::native::PollSource;

    #[pascal_class(name = "TOSHandle", unit = "Puy.IO.OSHandle")]
    pub type OsHandle = puy_ext::OsHandle;

    #[pascal_exception(name = "EPipeHandleClosed")]
    pub struct PipeHandleClosed;

    #[pascal_class(name = "TPipeHandle")]
    pub struct PipeHandle {
        stream: Option<Box<dyn ByteStream>>,
        closed: Rc<Cell<bool>>,
    }

    impl PipeHandle {
        pub(crate) fn new(stream: Box<dyn ByteStream>) -> Self {
            Self {
                stream: Some(stream),
                closed: Rc::default(),
            }
        }
    }

    #[pascal_class(name = "TPipeHandles")]
    pub struct PipeHandles {
        reader: Option<PipeHandle>,
        writer: Option<PipeHandle>,
    }

    #[pascal_function]
    pub fn open_pipe(ctx: &mut CallCtx<'_>) -> Result<PipeHandles, PasError> {
        let (reader, writer) = ctx
            .host()
            .process()?
            .pipe()
            .map_err(|err| failed(&err, "create pipe"))?;
        Ok(PipeHandles {
            reader: Some(PipeHandle::new(reader)),
            writer: Some(PipeHandle::new(writer)),
        })
    }

    #[pascal_methods]
    impl PipeHandles {
        pub fn take_reader(&mut self) -> Result<PipeHandle, PasError> {
            self.reader.take().ok_or_else(|| taken("read"))
        }

        pub fn take_writer(&mut self) -> Result<PipeHandle, PasError> {
            self.writer.take().ok_or_else(|| taken("write"))
        }
    }

    fn taken(end: &str) -> PasError {
        PasError::new("EInvalidOperation", format!("the {end} end was already taken"))
    }

    fn closed() -> PasError {
        PipeHandleClosed::error("the stream is closed")
    }

    fn failed(err: &HostError, operation: &str) -> PasError {
        PasError::host(err, format!("cannot {operation}: {}", err.fixed_text()))
    }

    /// A failure of a named pipe or FIFO operation. The anonymous pipes keep the wording of
    /// [`failed`].
    fn failed_named(err: &HostError, operation: &str) -> PasError {
        if err.kind == HostErrorKind::Unsupported {
            // The host names what it lacks ("named pipes are not available on this host").
            PasError::host(err, err.message.clone())
        } else {
            failed(err, operation)
        }
    }

    /// The prefix of the full name of a Windows named pipe, compared without case.
    const WINDOWS_PIPE_PREFIX: &str = r"\\.\pipe\";

    /// The longest Windows pipe path in UTF-16 units.
    const MAX_WINDOWS_PIPE_PATH: usize = 256;

    /// Checks the path of a FIFO before contacting the host.
    #[pascal_function]
    pub fn check_fifo_path(path: &str, operation: &str) -> Result<(), PasError> {
        let problem = if path.is_empty() {
            "the path is empty"
        } else if path.contains('\0') {
            "the path contains a NUL character"
        } else {
            return Ok(());
        };
        Err(PasError::argument(format!("{operation}: {problem}")))
    }

    /// Checks a named pipe name and returns the path it has on this host
    /// (`docs/design/net.md` 7). The checks that need no host come first.
    #[pascal_function]
    pub fn named_pipe_path(ctx: &mut CallCtx<'_>, name: &str, operation: &str) -> Result<String, PasError> {
        let invalid = |problem: &str| PasError::argument(format!("{operation}: {problem}"));
        if name.is_empty() {
            return Err(invalid("the name is empty"));
        }
        if name.contains('\0') {
            return Err(invalid("the name contains a NUL character"));
        }
        let namespace = ctx
            .host()
            .process()?
            .named_pipe_namespace()
            .map_err(|err| failed_named(&err, "find the named pipes"))?;
        let plain = || {
            name.chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
        };
        match namespace {
            PipeNamespace::Windows => {
                let full = name
                    .get(..WINDOWS_PIPE_PREFIX.len())
                    .is_some_and(|prefix| prefix.eq_ignore_ascii_case(WINDOWS_PIPE_PREFIX))
                    && name.len() > WINDOWS_PIPE_PREFIX.len();
                let path = if full {
                    name.to_owned()
                } else if plain() {
                    format!("{WINDOWS_PIPE_PREFIX}{name}")
                } else {
                    return Err(invalid("the name contains an invalid character"));
                };
                if path.encode_utf16().count() > MAX_WINDOWS_PIPE_PATH {
                    return Err(invalid("the name is too long"));
                }
                Ok(path)
            }
            PipeNamespace::Directory(dir) => {
                let path = if name.contains('/') {
                    name.to_owned()
                } else if plain() {
                    format!("{dir}/puy-pipe-{name}")
                } else {
                    return Err(invalid("the name contains an invalid character"));
                };
                if path.len() > puy_ext::MAX_UNIX_SOCKET_PATH {
                    return Err(invalid("the name is too long"));
                }
                Ok(path)
            }
        }
    }

    /// Connects to the named pipe at `path`; `nil` when every instance is busy.
    /// Abandoning the call closes the attempt.
    #[pascal_function(cancel = "drop")]
    pub fn try_connect_named_pipe(
        ctx: &mut CallCtx<'_>, path: &str, name: &str,
    ) -> impl Future<Output = Result<Option<PipeHandle>, PasError>> + 'static {
        let call = ctx.host().process().map(|process| process.named_pipe_connect(path));
        let name = name.to_owned();
        async move {
            let stream = call?.await
                .map_err(|err| failed_named(&err, &format!("connect to pipe '{name}'")))?;
            Ok(stream.map(PipeHandle::new))
        }
    }

    /// A listening named pipe of the host (or a closed one).
    #[pascal_class(name = "TNamedPipeListenerHandle")]
    pub struct NamedPipeListenerHandle {
        listener: Option<Box<dyn NamedPipeListener>>,
        closed: Rc<Cell<bool>>,
    }

    /// Creates the named pipe at `path` and listens on it.
    #[pascal_function]
    pub fn listen_named_pipe(
        ctx: &mut CallCtx<'_>, path: &str, name: &str,
    ) -> Result<NamedPipeListenerHandle, PasError> {
        let listener = ctx.host().process()?.named_pipe_listen(path)
            .map_err(|err| failed_named(&err, &format!("listen on pipe '{name}'")))?;
        Ok(NamedPipeListenerHandle { listener: Some(listener), closed: Rc::default() })
    }

    #[pascal_methods]
    impl NamedPipeListenerHandle {
        /// Waits for the next connection. Abandoning the call leaves it for the next one.
        #[pascal_function(cancel = "drop", watch = false)]
        pub fn accept(&mut self) -> impl Future<Output = Result<PipeHandle, PasError>> + 'static {
            let call = self
                .listener
                .as_mut()
                .map(|listener| listener.accept())
                .ok_or_else(listener_closed);
            let is_closed = Rc::clone(&self.closed);
            async move {
                let result = call?.await;
                if is_closed.get() {
                    return Err(listener_closed());
                }
                let stream = result.map_err(|err| failed_named(&err, "accept a connection"))?;
                Ok(PipeHandle::new(stream))
            }
        }

        /// What `TPoll` waits on.
        pub fn poll_source(&mut self) -> Result<PollSource, PasError> {
            let source = self.listener.as_ref().ok_or_else(listener_closed)?.poll_source();
            PollSource::of(source, "the named pipe listener")
        }

        /// The OS handle, lent to an extension (`docs/design/net.md` 10).
        pub fn os_handle(&mut self) -> Result<OsHandle, PasError> {
            let source = self.listener.as_ref().ok_or_else(listener_closed)?.os_handle();
            crate::puy_io_os_handle::lend(source, "the named pipe listener")
        }

        /// The OS handle, handed over to an extension; closes this object.
        pub fn detach_os_handle(&mut self) -> Result<OsHandle, PasError> {
            let held = self.listener.as_mut().ok_or_else(listener_closed)?;
            let source = held.os_handle();
            let handle = crate::puy_io_os_handle::detach(source, || held.take_os_handle(), "the named pipe listener")?;
            self.close();
            Ok(handle)
        }

        pub fn close(&mut self) {
            self.closed.set(true);
            self.listener = None;
        }
    }

    fn listener_closed() -> PasError {
        PipeHandleClosed::error("the listener is closed")
    }

    /// Creates a FIFO.
    #[pascal_function]
    pub fn create_fifo(ctx: &mut CallCtx<'_>, path: &str) -> Result<(), PasError> {
        ctx.host().process()?.fifo_create(path)
            .map_err(|err| failed_named(&err, &format!("create FIFO '{path}'")))
    }

    /// Opens the reading end of a FIFO once a writer has written. Abandoning the call closes it.
    #[pascal_function(cancel = "drop", watch = false)]
    pub fn open_fifo_reader(
        ctx: &mut CallCtx<'_>, path: &str,
    ) -> impl Future<Output = Result<PipeHandle, PasError>> + 'static {
        let call = ctx.host().process().map(|process| process.fifo_open_reader(path));
        let path = path.to_owned();
        async move {
            let stream = call?.await
                .map_err(|err| failed_named(&err, &format!("open FIFO '{path}'")))?;
            Ok(PipeHandle::new(stream))
        }
    }

    /// Opens the writing end of a FIFO; `nil` while no reader has it open.
    #[pascal_function]
    pub fn try_open_fifo_writer(ctx: &mut CallCtx<'_>, path: &str) -> Result<Option<PipeHandle>, PasError> {
        let stream = ctx.host().process()?.fifo_open_writer(path)
            .map_err(|err| failed_named(&err, &format!("open FIFO '{path}'")))?;
        Ok(stream.map(PipeHandle::new))
    }

    #[pascal_methods]
    impl PipeHandle {
        #[pascal_function(cancel = "drop", watch = false)]
        pub fn read(&mut self, count: i32) -> impl Future<Output = Result<Vec<u8>, PasError>> + 'static {
            let count = usize::try_from(count).map_err(|_| PasError::range_error("negative read count"));
            let call = count.and_then(|count| {
                self.stream.as_mut().map(|s| s.read(count)).ok_or_else(closed)
            });
            let is_closed = Rc::clone(&self.closed);
            async move {
                let result = call?.await;
                if is_closed.get() {
                    return Err(closed());
                }
                result.map_err(|err| failed(&err, "read from pipe"))
            }
        }

        #[pascal_function(cancel = "drop")]
        pub fn write(&mut self, bytes: &[u8], offset: i32, count: i32)
            -> impl Future<Output = Result<(), PasError>> + 'static
        {
            let part = usize::try_from(offset)
                .ok()
                .zip(usize::try_from(count).ok())
                .and_then(|(o, n)| bytes.get(o..o.checked_add(n)?));
            let part = part.ok_or_else(|| PasError::range_error(format!(
                "bytes {offset}..+{count} out of {} bytes", bytes.len()
            )));
            let call = part.and_then(|part| {
                self.stream.as_mut().map(|s| s.write(part)).ok_or_else(closed)
            });
            let is_closed = Rc::clone(&self.closed);
            async move {
                let result = call?.await;
                if is_closed.get() {
                    return Err(closed());
                }
                result.map_err(|err| failed(&err, "write to pipe"))
            }
        }

        /// What `TPoll` waits on.
        pub fn poll_source(&mut self) -> Result<PollSource, PasError> {
            let source = self.stream.as_ref().ok_or_else(closed)?.poll_source();
            PollSource::of(source, "the pipe")
        }

        /// The OS handle, lent to an extension (`docs/design/net.md` 10).
        pub fn os_handle(&mut self) -> Result<OsHandle, PasError> {
            let source = self.stream.as_ref().ok_or_else(closed)?.os_handle();
            crate::puy_io_os_handle::lend(source, "the pipe")
        }

        /// The OS handle, handed over to an extension; closes this object.
        pub fn detach_os_handle(&mut self) -> Result<OsHandle, PasError> {
            let held = self.stream.as_mut().ok_or_else(closed)?;
            let source = held.os_handle();
            let handle = crate::puy_io_os_handle::detach(source, || held.take_os_handle(), "the pipe")?;
            self.close();
            Ok(handle)
        }

        pub fn close(&mut self) {
            self.closed.set(true);
            self.stream = None;
        }
    }
}
