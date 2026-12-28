//! Name resolution and socket handles for `Puy.Net.Sockets`. The Pascal unit raises
//! `ESocketError` from the `EInOutError` of a host failure, and `EStreamError` from
//! `ESocketHandleClosed`.

#[puy_ext::pascal_module(unit = "Puy.Net.Sockets.Native")]
pub mod native {
    use std::cell::Cell;
    use std::future::Future;
    use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
    use std::rc::Rc;

    use puy_ext::prelude::*;
    use puy_ext::{
        ByteStream, BytesArg, HostError, HostErrorKind, NetworkInterface, SocketOption,
        SocketOptionValue, TcpListener, TcpStream, UdpSocket, UnixListener, UnixStream,
    };

    use crate::stream_write::write_part;

    #[pascal_class(name = "TPollSource", unit = "Puy.IO.Native")]
    pub type PollSource = crate::puy_io::native::PollSource;

    #[pascal_class(name = "TOSHandle", unit = "Puy.IO.OSHandle")]
    pub type OsHandle = puy_ext::OsHandle;

    #[pascal_function(cancel = "detach")]
    pub fn resolve_host(
        ctx: &mut CallCtx<'_>,
        host: &str,
    ) -> impl Future<Output = Result<Vec<Vec<u8>>, PasError>> + 'static {
        let host = host.to_owned();
        let call = ctx.host().net().map(|net| net.resolve(&host));
        async move {
            let addresses = call?
                .await
                .and_then(|addresses| {
                    if addresses.is_empty() {
                        Err(HostError::new(HostErrorKind::HostNotFound, "no addresses"))
                    } else {
                        Ok(addresses)
                    }
                })
                .map_err(|err| {
                    let message = format!("cannot resolve host '{host}': {}", err.fixed_text());
                    PasError::host(&err, message)
                })?;
            Ok(addresses.into_iter().map(|ip| address_bytes(&ip)).collect())
        }
    }

    /// An address (4 or 16 bytes in network order) and the bits of its subnet's prefix.
    #[pascal_record(name = "TNativeInterfaceAddress")]
    pub struct NativeInterfaceAddress {
        pub address: Vec<u8>,
        pub prefix_length: i32,
    }

    #[pascal_record(name = "TNativeNetworkInterface")]
    pub struct NativeNetworkInterface {
        pub name: String,
        pub index: i32,
        pub addresses: Vec<NativeInterfaceAddress>,
        pub is_up: bool,
        pub is_loopback: bool,
    }

    /// The network interfaces of the machine (`TNetworkInterface.All`).
    #[pascal_function(cancel = "detach")]
    pub fn list_interfaces(
        ctx: &mut CallCtx<'_>,
    ) -> impl Future<Output = Result<Vec<NativeNetworkInterface>, PasError>> + 'static {
        let call = ctx.host().net().map(|net| net.interfaces());
        async move {
            let interfaces = call?
                .await
                .map_err(|err| failed_or_unsupported(&err, "list the network interfaces"))?;
            Ok(interfaces.into_iter().map(native_interface).collect())
        }
    }

    fn native_interface(interface: NetworkInterface) -> NativeNetworkInterface {
        NativeNetworkInterface {
            name: interface.name,
            index: i32::try_from(interface.index).unwrap_or(i32::MAX),
            addresses: interface
                .addresses
                .iter()
                .map(|address| NativeInterfaceAddress {
                    address: address_bytes(&address.ip),
                    prefix_length: i32::from(address.prefix_length),
                })
                .collect(),
            is_up: interface.is_up,
            is_loopback: interface.is_loopback,
        }
    }

    /// An operation found its handle closed by another task.
    #[pascal_exception(name = "ESocketHandleClosed")]
    pub struct SocketHandleClosed;

    /// An address (4 or 16 bytes in network order) and a port.
    #[pascal_record(name = "TNativeEndPoint")]
    pub struct NativeEndPoint {
        pub address: Vec<u8>,
        pub port: i32,
    }

    /// A connected TCP stream of the host (or a closed one).
    #[pascal_class(name = "TTcpHandle")]
    pub struct TcpHandle {
        stream: Option<Box<dyn TcpStream>>,
        closed: Rc<Cell<bool>>,
        /// Taken once connected: the OS forgets the peer once the connection is gone.
        local: Result<SocketAddr, HostError>,
        remote: Result<SocketAddr, HostError>,
    }

    impl TcpHandle {
        fn new(stream: Box<dyn TcpStream>) -> Self {
            Self {
                local: stream.local_addr(),
                remote: stream.peer_addr(),
                stream: Some(stream),
                closed: Rc::default(),
            }
        }

        fn stream(&mut self) -> Result<&mut Box<dyn TcpStream>, PasError> {
            self.stream.as_mut().ok_or_else(|| closed("stream"))
        }
    }

    /// A listening TCP socket of the host (or a closed one).
    #[pascal_class(name = "TTcpListenerHandle")]
    pub struct TcpListenerHandle {
        listener: Option<Box<dyn TcpListener>>,
        closed: Rc<Cell<bool>>,
    }

    /// A connected Unix domain stream of the host (or a closed one).
    #[pascal_class(name = "TUnixHandle")]
    pub struct UnixHandle {
        stream: Option<Box<dyn UnixStream>>,
        closed: Rc<Cell<bool>>,
    }

    impl UnixHandle {
        fn new(stream: Box<dyn UnixStream>) -> Self {
            Self { stream: Some(stream), closed: Rc::default() }
        }

        fn stream(&mut self) -> Result<&mut Box<dyn UnixStream>, PasError> {
            self.stream.as_mut().ok_or_else(|| closed("stream"))
        }
    }

    /// A listening Unix domain socket of the host (or a closed one).
    #[pascal_class(name = "TUnixListenerHandle")]
    pub struct UnixListenerHandle {
        listener: Option<Box<dyn UnixListener>>,
        closed: Rc<Cell<bool>>,
    }

    /// A datagram with its source.
    #[pascal_record(name = "TNativeDatagram")]
    pub struct NativeDatagram {
        pub data: Vec<u8>,
        pub address: Vec<u8>,
        pub port: i32,
    }

    /// A bound UDP socket of the host (or a closed one).
    #[pascal_class(name = "TUdpHandle")]
    pub struct UdpHandle {
        socket: Option<Box<dyn UdpSocket>>,
        closed: Rc<Cell<bool>>,
    }

    impl UdpHandle {
        fn socket(&mut self) -> Result<&mut Box<dyn UdpSocket>, PasError> {
            self.socket.as_mut().ok_or_else(|| closed("socket"))
        }
    }

    fn address_bytes(ip: &IpAddr) -> Vec<u8> {
        match ip {
            IpAddr::V4(addr) => addr.octets().to_vec(),
            IpAddr::V6(addr) => addr.octets().to_vec(),
        }
    }

    fn socket_address(address: &[u8], port: i32) -> Result<SocketAddr, PasError> {
        let port = u16::try_from(port)
            .map_err(|_| PasError::range_error(format!("port {port} out of range")))?;
        Ok(SocketAddr::new(ip_address(address)?, port))
    }

    fn ip_address(address: &[u8]) -> Result<IpAddr, PasError> {
        if let Ok(octets) = <[u8; 4]>::try_from(address) {
            Ok(Ipv4Addr::from(octets).into())
        } else if let Ok(octets) = <[u8; 16]>::try_from(address) {
            Ok(Ipv6Addr::from(octets).into())
        } else {
            Err(PasError::range_error(format!(
                "an address has 4 or 16 bytes, not {}",
                address.len()
            )))
        }
    }

    fn end_point(address: Result<SocketAddr, HostError>, what: &str) -> Result<NativeEndPoint, PasError> {
        let address = address.map_err(|err| failed(&err, &format!("get the {what} address")))?;
        Ok(NativeEndPoint {
            address: address_bytes(&address.ip()),
            port: i32::from(address.port()),
        })
    }

    /// The option numbered as in `TTcpClient` and `TUdpSocket` (`Puy.Net.Sockets`), with its
    /// property name.
    fn socket_option(which: i32) -> Result<(SocketOption, &'static str), PasError> {
        Ok(match which {
            0 => (SocketOption::NoDelay, "NoDelay"),
            1 => (SocketOption::KeepAlive, "KeepAlive"),
            2 => (SocketOption::SendBufferSize, "SendBufferSize"),
            3 => (SocketOption::ReceiveBufferSize, "ReceiveBufferSize"),
            4 => (SocketOption::Broadcast, "Broadcast"),
            5 => (SocketOption::Ttl, "Ttl"),
            6 => (SocketOption::MulticastTtl, "MulticastTtl"),
            7 => (SocketOption::MulticastLoopback, "MulticastLoopback"),
            _ => return Err(PasError::range_error(format!("socket option {which} out of range"))),
        })
    }

    /// A value as the Pascal property holds it: a Boolean as 0 or 1, no keep-alive as -1.
    fn option_integer(value: SocketOptionValue) -> i32 {
        let size = |bytes: u32| i32::try_from(bytes).unwrap_or(i32::MAX);
        match value {
            SocketOptionValue::NoDelay(on)
            | SocketOptionValue::Broadcast(on)
            | SocketOptionValue::MulticastLoopback(on) => i32::from(on),
            SocketOptionValue::KeepAlive(None) => -1,
            SocketOptionValue::KeepAlive(Some(seconds)) => size(seconds),
            SocketOptionValue::SendBufferSize(bytes)
            | SocketOptionValue::ReceiveBufferSize(bytes)
            | SocketOptionValue::Ttl(bytes)
            | SocketOptionValue::MulticastTtl(bytes) => size(bytes),
        }
    }

    /// The reverse of [`option_integer`]; the Pascal unit has checked the range.
    fn option_value(option: SocketOption, value: i32) -> Result<SocketOptionValue, PasError> {
        let unsigned = || {
            u32::try_from(value)
                .map_err(|_| PasError::range_error(format!("socket option value {value} out of range")))
        };
        Ok(match option {
            SocketOption::NoDelay => SocketOptionValue::NoDelay(value != 0),
            SocketOption::KeepAlive if value == -1 => SocketOptionValue::KeepAlive(None),
            SocketOption::KeepAlive => SocketOptionValue::KeepAlive(Some(unsigned()?)),
            SocketOption::SendBufferSize => SocketOptionValue::SendBufferSize(unsigned()?),
            SocketOption::ReceiveBufferSize => SocketOptionValue::ReceiveBufferSize(unsigned()?),
            SocketOption::Broadcast => SocketOptionValue::Broadcast(value != 0),
            SocketOption::Ttl => SocketOptionValue::Ttl(unsigned()?),
            SocketOption::MulticastTtl => SocketOptionValue::MulticastTtl(unsigned()?),
            SocketOption::MulticastLoopback => SocketOptionValue::MulticastLoopback(value != 0),
        })
    }

    fn closed(what: &str) -> PasError {
        SocketHandleClosed::error(format!("the {what} is closed"))
    }

    fn failed(err: &HostError, operation: &str) -> PasError {
        PasError::host(err, format!("cannot {operation}: {}", err.fixed_text()))
    }

    /// Checks the original UTF-8 path before starting a timeout or contacting the host.
    #[pascal_function]
    pub fn check_unix_path(path: &str, operation: &str) -> Result<(), PasError> {
        let problem = if path.is_empty() {
            "the path is empty"
        } else if path.as_bytes().contains(&0) {
            "the path contains a NUL character"
        } else if path.len() > puy_ext::MAX_UNIX_SOCKET_PATH {
            "the path is too long"
        } else {
            return Ok(());
        };
        Err(PasError::argument(format!("{operation}: {problem}")))
    }

    /// Like [`failed`], but a host without the operation says so in its own words.
    fn failed_or_unsupported(err: &HostError, operation: &str) -> PasError {
        if err.kind == HostErrorKind::Unsupported {
            PasError::host(err, err.message.clone())
        } else {
            failed(err, operation)
        }
    }

    /// Connects to a Unix domain socket. Abandoning the call closes the attempt.
    #[pascal_function(cancel = "drop")]
    pub fn unix_connect(
        ctx: &mut CallCtx<'_>, path: &str,
    ) -> impl Future<Output = Result<UnixHandle, PasError>> + 'static {
        let path = path.to_owned();
        let call = ctx.host().net().map(|net| net.unix_connect(&path));
        async move {
            let stream = call?.await
                .map_err(|err| failed_or_unsupported(&err, &format!("connect to '{path}'")))?;
            Ok(UnixHandle::new(stream))
        }
    }

    /// Starts listening on a Unix domain socket.
    #[pascal_function]
    pub fn unix_listen(ctx: &mut CallCtx<'_>, path: &str, backlog: i32) -> Result<UnixListenerHandle, PasError> {
        let backlog = u32::try_from(backlog)
            .map_err(|_| PasError::range_error(format!("backlog {backlog} out of range")))?;
        let listener = ctx.host().net()?.unix_listen(path, backlog)
            .map_err(|err| failed_or_unsupported(&err, &format!("listen on '{path}'")))?;
        Ok(UnixListenerHandle { listener: Some(listener), closed: Rc::default() })
    }

    /// Connects to one address. Abandoning the call closes the socket of the attempt.
    #[pascal_function(cancel = "drop")]
    pub fn tcp_connect(
        ctx: &mut CallCtx<'_>,
        address: &[u8],
        port: i32,
    ) -> impl Future<Output = Result<TcpHandle, PasError>> + 'static {
        let call = socket_address(address, port).and_then(|to| {
            let net = ctx.host().net()?;
            Ok((to, net.tcp_connect(to)))
        });
        async move {
            let (to, call) = call?;
            let stream = call
                .await
                .map_err(|err| failed(&err, &format!("connect to {to}")))?;
            Ok(TcpHandle::new(stream))
        }
    }

    /// Binds a listener to the address and port and starts listening. Abandoning the call gives
    /// the port up.
    #[pascal_function(cancel = "drop")]
    pub fn tcp_listen(
        ctx: &mut CallCtx<'_>,
        address: &[u8],
        port: i32,
        backlog: i32,
    ) -> impl Future<Output = Result<TcpListenerHandle, PasError>> + 'static {
        let call = socket_address(address, port).and_then(|at| {
            let backlog = u32::try_from(backlog)
                .map_err(|_| PasError::range_error(format!("backlog {backlog} out of range")))?;
            Ok((at, ctx.host().net()?.tcp_listen(at, backlog)))
        });
        async move {
            let (at, call) = call?;
            let listener = call
                .await
                .map_err(|err| failed(&err, &format!("listen on {at}")))?;
            Ok(TcpListenerHandle {
                listener: Some(listener),
                closed: Rc::default(),
            })
        }
    }

    /// The listeners the parent process passed (`TTcpListener.PassedListeners`), until Pascal
    /// takes each.
    #[pascal_class(name = "TPassedListeners")]
    pub struct PassedListeners {
        listeners: Vec<Option<Box<dyn TcpListener>>>,
    }

    #[pascal_methods]
    impl PassedListeners {
        pub fn count(&self) -> i32 {
            self.listeners.len() as i32
        }

        pub fn take(&mut self, index: i32) -> Option<TcpListenerHandle> {
            let listener = self.listeners.get_mut(usize::try_from(index).ok()?)?.take()?;
            Some(TcpListenerHandle { listener: Some(listener), closed: Rc::default() })
        }
    }

    /// Takes the listeners the parent process passed, once; none without the host's `Net`.
    #[pascal_function]
    pub fn take_passed_tcp_listeners(ctx: &mut CallCtx<'_>) -> Result<PassedListeners, PasError> {
        let listeners = match ctx.host().net() {
            Ok(net) => net.take_passed_tcp_listeners().map_err(|err| {
                let message = format!(
                    "cannot take the listeners passed by the parent process: {}",
                    if err.os_code.is_some() { err.fixed_text() } else { &err.message }
                );
                PasError::host(&err, message)
            })?,
            Err(_) => Vec::new(),
        };
        Ok(PassedListeners { listeners: listeners.into_iter().map(Some).collect() })
    }

    /// Binds a UDP socket to the address and port.
    #[pascal_function]
    pub fn udp_bind(ctx: &mut CallCtx<'_>, address: &[u8], port: i32) -> Result<UdpHandle, PasError> {
        let at = socket_address(address, port)?;
        let socket = ctx
            .host()
            .net()?
            .udp_bind(at)
            .map_err(|err| failed(&err, &format!("bind to {at}")))?;
        Ok(UdpHandle {
            socket: Some(socket),
            closed: Rc::default(),
        })
    }

    #[pascal_methods]
    impl TcpHandle {
        /// Up to `Count` bytes; none at the end of the stream.
        #[pascal_function(cancel = "drop", watch = false)]
        pub fn read(&mut self, count: i32) -> impl Future<Output = Result<Vec<u8>, PasError>> + 'static {
            let count = usize::try_from(count).map_err(|_| PasError::range_error("negative read count"));
            let call = count.and_then(|count| Ok(self.stream()?.read(count)));
            let is_closed = Rc::clone(&self.closed);
            async move {
                let result = call?.await;
                if is_closed.get() {
                    return Err(closed("stream"));
                }
                result.map_err(|err| failed(&err, "read from socket"))
            }
        }

        /// Writes the `Count` bytes of `Bytes` at `Offset`.
        #[pascal_function(cancel = "drop")]
        pub fn write(&mut self, ctx: &mut CallCtx<'_>, bytes: BytesArg, offset: i32, count: i32)
            -> impl Future<Output = Result<(), PasError>> + 'static
        {
            let stream = self.stream().map(|s| &mut **s as &mut dyn ByteStream);
            let call = write_part(ctx, stream, bytes, offset, count);
            let is_closed = Rc::clone(&self.closed);
            async move {
                let result = call?.await;
                if is_closed.get() {
                    return Err(closed("stream"));
                }
                result.map_err(|err| failed(&err, "write to socket"))
            }
        }

        pub fn shutdown_write(&mut self) -> Result<(), PasError> {
            self.stream()?
                .shutdown_write()
                .map_err(|err| failed(&err, "shut down the socket"))
        }

        pub fn local_end_point(&mut self) -> Result<NativeEndPoint, PasError> {
            self.stream()?;
            end_point(self.local.clone(), "local")
        }

        pub fn remote_end_point(&mut self) -> Result<NativeEndPoint, PasError> {
            self.stream()?;
            end_point(self.remote.clone(), "remote")
        }

        /// Option `Which` (0 `NoDelay`, 1 `KeepAlive`, 2 `SendBufferSize`, 3
        /// `ReceiveBufferSize`) as an integer: a Boolean as 0 or 1, no keep-alive as -1.
        pub fn option(&mut self, which: i32) -> Result<i32, PasError> {
            let (option, name) = socket_option(which)?;
            let value = self
                .stream()?
                .option(option)
                .map_err(|err| failed(&err, &format!("read the socket option {name}")))?;
            Ok(option_integer(value))
        }

        /// Sets option `Which` (numbered as in `Option`) to `Value`.
        pub fn set_option(&mut self, which: i32, value: i32) -> Result<(), PasError> {
            let (option, name) = socket_option(which)?;
            let value = option_value(option, value)?;
            self.stream()?
                .set_option(value)
                .map_err(|err| failed(&err, &format!("set the socket option {name}")))
        }

        /// What `TPoll` waits on.
        pub fn poll_source(&mut self) -> Result<PollSource, PasError> {
            let source = self.stream.as_ref().ok_or_else(|| closed("stream"))?.poll_source();
            PollSource::of(source, "the TCP stream")
        }

        /// The OS handle, lent to an extension (`docs/design/net.md` 10).
        pub fn os_handle(&mut self) -> Result<OsHandle, PasError> {
            let source = self.stream.as_ref().ok_or_else(|| closed("stream"))?.os_handle();
            crate::puy_io_os_handle::lend(source, "the TCP stream")
        }

        /// The OS handle, handed over to an extension; closes this object.
        pub fn detach_os_handle(&mut self) -> Result<OsHandle, PasError> {
            let held = self.stream.as_mut().ok_or_else(|| closed("stream"))?;
            let source = held.os_handle();
            let handle = crate::puy_io_os_handle::detach(source, || held.take_os_handle(), "the TCP stream")?;
            self.close();
            Ok(handle)
        }

        pub fn close(&mut self) {
            self.closed.set(true);
            self.stream = None;
        }
    }

    #[pascal_methods]
    impl TcpListenerHandle {
        /// Waits for the next connection. Abandoning the call leaves it for the next one.
        #[pascal_function(cancel = "drop", watch = false)]
        pub fn accept(&mut self) -> impl Future<Output = Result<TcpHandle, PasError>> + 'static {
            let call = self
                .listener
                .as_mut()
                .map(|listener| listener.accept())
                .ok_or_else(|| closed("listener"));
            let is_closed = Rc::clone(&self.closed);
            async move {
                let result = call?.await;
                if is_closed.get() {
                    return Err(closed("listener"));
                }
                let stream = result.map_err(|err| failed(&err, "accept a connection"))?;
                Ok(TcpHandle::new(stream))
            }
        }

        pub fn local_end_point(&mut self) -> Result<NativeEndPoint, PasError> {
            let listener = self.listener.as_mut().ok_or_else(|| closed("listener"))?;
            end_point(listener.local_addr(), "local")
        }

        /// What `TPoll` waits on.
        pub fn poll_source(&mut self) -> Result<PollSource, PasError> {
            let source = self.listener.as_ref().ok_or_else(|| closed("listener"))?.poll_source();
            PollSource::of(source, "the TCP listener")
        }

        /// The OS handle, lent to an extension (`docs/design/net.md` 10).
        pub fn os_handle(&mut self) -> Result<OsHandle, PasError> {
            let source = self.listener.as_ref().ok_or_else(|| closed("listener"))?.os_handle();
            crate::puy_io_os_handle::lend(source, "the TCP listener")
        }

        /// The OS handle, handed over to an extension; closes this object.
        pub fn detach_os_handle(&mut self) -> Result<OsHandle, PasError> {
            let held = self.listener.as_mut().ok_or_else(|| closed("listener"))?;
            let source = held.os_handle();
            let handle = crate::puy_io_os_handle::detach(source, || held.take_os_handle(), "the TCP listener")?;
            self.close();
            Ok(handle)
        }

        pub fn close(&mut self) {
            self.closed.set(true);
            self.listener = None;
        }
    }

    #[pascal_methods]
    impl UnixHandle {
        /// Up to `Count` bytes; none at the end of the stream.
        #[pascal_function(cancel = "drop", watch = false)]
        pub fn read(&mut self, count: i32) -> impl Future<Output = Result<Vec<u8>, PasError>> + 'static {
            let count = usize::try_from(count).map_err(|_| PasError::range_error("negative read count"));
            let call = count.and_then(|count| Ok(self.stream()?.read(count)));
            let is_closed = Rc::clone(&self.closed);
            async move {
                let result = call?.await;
                if is_closed.get() {
                    return Err(closed("stream"));
                }
                result.map_err(|err| failed(&err, "read from socket"))
            }
        }

        /// Writes the `Count` bytes of `Bytes` at `Offset`.
        #[pascal_function(cancel = "drop")]
        pub fn write(&mut self, ctx: &mut CallCtx<'_>, bytes: BytesArg, offset: i32, count: i32)
            -> impl Future<Output = Result<(), PasError>> + 'static
        {
            let stream = self.stream().map(|s| &mut **s as &mut dyn ByteStream);
            let call = write_part(ctx, stream, bytes, offset, count);
            let is_closed = Rc::clone(&self.closed);
            async move {
                let result = call?.await;
                if is_closed.get() {
                    return Err(closed("stream"));
                }
                result.map_err(|err| failed(&err, "write to socket"))
            }
        }

        pub fn shutdown_write(&mut self) -> Result<(), PasError> {
            self.stream()?
                .shutdown_write()
                .map_err(|err| failed(&err, "shut down the socket"))
        }

        /// What `TPoll` waits on.
        pub fn poll_source(&mut self) -> Result<PollSource, PasError> {
            let source = self.stream.as_ref().ok_or_else(|| closed("stream"))?.poll_source();
            PollSource::of(source, "the Unix domain stream")
        }

        /// The OS handle, lent to an extension (`docs/design/net.md` 10).
        pub fn os_handle(&mut self) -> Result<OsHandle, PasError> {
            let source = self.stream.as_ref().ok_or_else(|| closed("stream"))?.os_handle();
            crate::puy_io_os_handle::lend(source, "the Unix domain stream")
        }

        /// The OS handle, handed over to an extension; closes this object.
        pub fn detach_os_handle(&mut self) -> Result<OsHandle, PasError> {
            let held = self.stream.as_mut().ok_or_else(|| closed("stream"))?;
            let source = held.os_handle();
            let handle = crate::puy_io_os_handle::detach(source, || held.take_os_handle(), "the Unix domain stream")?;
            self.close();
            Ok(handle)
        }

        pub fn close(&mut self) {
            self.closed.set(true);
            self.stream = None;
        }
    }

    #[pascal_methods]
    impl UnixListenerHandle {
        /// Waits for the next connection. Abandoning the call leaves it for the next one.
        #[pascal_function(cancel = "drop", watch = false)]
        pub fn accept(&mut self) -> impl Future<Output = Result<UnixHandle, PasError>> + 'static {
            let call = self
                .listener
                .as_mut()
                .map(|listener| listener.accept())
                .ok_or_else(|| closed("listener"));
            let is_closed = Rc::clone(&self.closed);
            async move {
                let result = call?.await;
                if is_closed.get() {
                    return Err(closed("listener"));
                }
                let stream = result.map_err(|err| failed(&err, "accept a connection"))?;
                Ok(UnixHandle::new(stream))
            }
        }

        /// What `TPoll` waits on.
        pub fn poll_source(&mut self) -> Result<PollSource, PasError> {
            let source = self.listener.as_ref().ok_or_else(|| closed("listener"))?.poll_source();
            PollSource::of(source, "the Unix domain listener")
        }

        /// The OS handle, lent to an extension (`docs/design/net.md` 10).
        pub fn os_handle(&mut self) -> Result<OsHandle, PasError> {
            let source = self.listener.as_ref().ok_or_else(|| closed("listener"))?.os_handle();
            crate::puy_io_os_handle::lend(source, "the Unix domain listener")
        }

        /// The OS handle, handed over to an extension; closes this object.
        pub fn detach_os_handle(&mut self) -> Result<OsHandle, PasError> {
            let held = self.listener.as_mut().ok_or_else(|| closed("listener"))?;
            let source = held.os_handle();
            let handle = crate::puy_io_os_handle::detach(source, || held.take_os_handle(), "the Unix domain listener")?;
            self.close();
            Ok(handle)
        }

        pub fn close(&mut self) {
            self.closed.set(true);
            self.listener = None;
        }
    }

    #[pascal_methods]
    impl UdpHandle {
        /// Sets the peer of `Send` and the only source of received datagrams.
        pub fn connect(&mut self, address: &[u8], port: i32) -> Result<(), PasError> {
            let to = socket_address(address, port)?;
            self.socket()?
                .connect(to)
                .map_err(|err| failed(&err, &format!("connect to {to}")))
        }

        /// Sends `Bytes` as one datagram to the address and port.
        #[pascal_function(cancel = "drop")]
        pub fn send_to(&mut self, bytes: &[u8], address: &[u8], port: i32)
            -> impl Future<Output = Result<(), PasError>> + 'static
        {
            let call = socket_address(address, port)
                .and_then(|to| Ok((to, self.socket()?.send_to(bytes, to))));
            let is_closed = Rc::clone(&self.closed);
            async move {
                let (to, call) = call?;
                let result = call.await;
                if is_closed.get() {
                    return Err(closed("socket"));
                }
                result.map_err(|err| failed(&err, &format!("send to {to}")))
            }
        }

        /// Sends `Bytes` as one datagram to the peer.
        #[pascal_function(cancel = "drop")]
        pub fn send(&mut self, bytes: &[u8]) -> impl Future<Output = Result<(), PasError>> + 'static {
            let call = self.socket().map(|socket| socket.send(bytes));
            let is_closed = Rc::clone(&self.closed);
            async move {
                let result = call?.await;
                if is_closed.get() {
                    return Err(closed("socket"));
                }
                result.map_err(|err| failed(&err, "send to socket"))
            }
        }

        /// The next datagram, cut to `MaxSize` bytes, with its source.
        #[pascal_function(cancel = "drop", watch = false)]
        pub fn receive_from(&mut self, max_size: i32)
            -> impl Future<Output = Result<NativeDatagram, PasError>> + 'static
        {
            let max = usize::try_from(max_size)
                .ok()
                .filter(|&max| max > 0)
                .ok_or_else(|| PasError::range_error(format!("receive size {max_size} out of range")));
            let call = max.and_then(|max| Ok(self.socket()?.recv_from(max)));
            let is_closed = Rc::clone(&self.closed);
            async move {
                let result = call?.await;
                if is_closed.get() {
                    return Err(closed("socket"));
                }
                let (data, from) = result.map_err(|err| failed(&err, "receive from socket"))?;
                Ok(NativeDatagram {
                    data,
                    address: address_bytes(&from.ip()),
                    port: i32::from(from.port()),
                })
            }
        }

        /// Joins (`Join`) or leaves the multicast group on the interface with the index.
        pub fn change_group(&mut self, group: &[u8], interface_index: i32, join: bool) -> Result<(), PasError> {
            let group = ip_address(group)?;
            let interface = u32::try_from(interface_index)
                .map_err(|_| PasError::range_error(format!("interface index {interface_index} out of range")))?;
            let socket = self.socket()?;
            let (result, verb) = if join {
                (socket.join_multicast(group, interface), "join")
            } else {
                (socket.leave_multicast(group, interface), "leave")
            };
            result.map_err(|err| failed(&err, &format!("{verb} the multicast group {group}")))
        }

        pub fn local_end_point(&mut self) -> Result<NativeEndPoint, PasError> {
            let socket = self.socket()?;
            end_point(socket.local_addr(), "local")
        }

        /// Option `Which` (4 `Broadcast`, 5 `Ttl`, 6 `MulticastTtl`, 7 `MulticastLoopback`) as
        /// an integer: a Boolean as 0 or 1.
        pub fn option(&mut self, which: i32) -> Result<i32, PasError> {
            let (option, name) = socket_option(which)?;
            let value = self
                .socket()?
                .option(option)
                .map_err(|err| failed(&err, &format!("read the socket option {name}")))?;
            Ok(option_integer(value))
        }

        /// Sets option `Which` (numbered as in `Option`) to `Value`.
        pub fn set_option(&mut self, which: i32, value: i32) -> Result<(), PasError> {
            let (option, name) = socket_option(which)?;
            let value = option_value(option, value)?;
            self.socket()?
                .set_option(value)
                .map_err(|err| failed(&err, &format!("set the socket option {name}")))
        }

        /// What `TPoll` waits on.
        pub fn poll_source(&mut self) -> Result<PollSource, PasError> {
            let source = self.socket.as_ref().ok_or_else(|| closed("socket"))?.poll_source();
            PollSource::of(source, "the UDP socket")
        }

        /// The OS handle, lent to an extension (`docs/design/net.md` 10).
        pub fn os_handle(&mut self) -> Result<OsHandle, PasError> {
            let source = self.socket.as_ref().ok_or_else(|| closed("socket"))?.os_handle();
            crate::puy_io_os_handle::lend(source, "the UDP socket")
        }

        /// The OS handle, handed over to an extension; closes this object.
        pub fn detach_os_handle(&mut self) -> Result<OsHandle, PasError> {
            let held = self.socket.as_mut().ok_or_else(|| closed("socket"))?;
            let source = held.os_handle();
            let handle = crate::puy_io_os_handle::detach(source, || held.take_os_handle(), "the UDP socket")?;
            self.close();
            Ok(handle)
        }

        pub fn close(&mut self) {
            self.closed.set(true);
            self.socket = None;
        }
    }
}
