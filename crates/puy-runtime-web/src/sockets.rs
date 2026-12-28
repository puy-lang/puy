//! The section `sockets` (M6-109): TCP and the resolution of names (`Net`; `docs/design/wasm.md`
//! 4.13.5, `docs/spec/web.md` 3.8, 6.2). The glue's option `network` chooses what the run has:
//!
//! - `loopback`: the network inside the page ([`PageNet`]; Rust only): virtual listeners, and
//!   connections in memory to them from the loopback addresses. The glue is told when a listener
//!   opens or closes (`network.onListeners`), and hands the listeners the connections of
//!   `run.network.connect(port)`.
//! - `connect`: the connections outside the page (outside the loopback addresses, or every
//!   address without `loopback`) go to `network.connect({ address, port })`, which gives a pair
//!   of byte streams ([`stream::GlueStream`]).
//! - `resolve`: the names other than `localhost` (with `loopback`) and numeric addresses are
//!   resolved by `network.resolve(name)`.
//!
//! In a run that may start child processes, the network inside the page is one for the whole tree
//! of processes, and so are the names of the named pipes (`crate::listeners`). A connection that
//! stays in one process is still Rust only.
//!
//! A section of the runtime (`docs/spec/web.md` 2): its imports are in the section `sockets` of
//! `crate::imports` and of the glue, its capabilities go into the `HostSet` through [`install`]
//! and its extensions into the runtime's set through [`extend`].
//!
//! The glue sets the network of the run with the export `puy_network` before it makes the
//! `HostSet` (`puy_start`, or an embedder's export such as `puy_files`); every isolate of the run
//! gets a `Net` on the same network. Without `loopback` or `connect` the run has no `Net`.

mod page;
pub(crate) mod stream;

use std::cell::RefCell;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::Arc;

use puy_host::{
    HostError, HostErrorKind, HostFuture, Net, TcpListener, TcpStream, TlsHost, UdpSocket,
    UnixListener, UnixStream, ready,
};

pub(crate) use page::{Key, MemoryListener, PageNet};
pub(crate) use stream::GlueStream;

// The bits of the export `puy_network`: what the glue's `network` has (only the browser sets them)
#[cfg_attr(
    not(any(test, all(target_arch = "wasm32", target_os = "unknown"))),
    allow(dead_code)
)]
const LOOPBACK: u32 = 1;
#[cfg_attr(
    not(any(test, all(target_arch = "wasm32", target_os = "unknown"))),
    allow(dead_code)
)]
const CONNECT: u32 = 2;
#[cfg_attr(
    not(any(test, all(target_arch = "wasm32", target_os = "unknown"))),
    allow(dead_code)
)]
const RESOLVE: u32 = 4;
/// The run is a process of a tree, which shares the ports and the names of pipes.
#[cfg_attr(
    not(any(test, all(target_arch = "wasm32", target_os = "unknown"))),
    allow(dead_code)
)]
const TREE: u32 = 8;

/// What the network refuses: TLS, UDP and Unix domain sockets (`ENotSupportedException`).
const NO_TLS: &str = "TLS is not available in the browser";
const NO_UDP: &str = "UDP is not available in the browser";
const NO_UNIX: &str = "Unix domain sockets are not available in the browser";
/// Outside the loopback addresses without `network.connect`.
const OUTSIDE: &str = "the network of the page reaches only the loopback addresses";
/// A listener without the network inside the page.
const NO_LISTEN: &str = "listening needs the network inside the page";

/// The network of the run, as the glue set it.
#[derive(Clone)]
struct Network {
    /// The network inside the page (`network.loopback`).
    page: Option<PageNet>,
    /// The named pipes of the tree of processes: the same table as `page`, if there is one.
    pipes: Option<PageNet>,
    /// `network.connect`.
    outside: bool,
    /// `network.resolve`.
    names: bool,
}

thread_local! {
    // The network of the run of this instance (`puy_network`), shared by every isolate
    static NETWORK: RefCell<Option<Network>> = const { RefCell::new(None) };
}

/// Sets the network of the run from the bits of `puy_network`: a new network inside the page for
/// [`LOOPBACK`].
#[cfg_attr(
    not(any(test, all(target_arch = "wasm32", target_os = "unknown"))),
    allow(dead_code)
)]
fn set_network(flags: u32) {
    let tree = flags & TREE != 0;
    let net = PageNet::new(tree);
    let network = Network {
        page: (flags & LOOPBACK != 0).then(|| net.clone()),
        pipes: tree.then_some(net),
        outside: flags & CONNECT != 0,
        names: flags & RESOLVE != 0,
    };
    NETWORK.set(Some(network));
}

/// Whether the run has the network inside the page (the section `serve` gives the receiver then).
pub(crate) fn has_loopback() -> bool {
    NETWORK.with_borrow(|n| n.as_ref().is_some_and(|n| n.page.is_some()))
}

/// The named pipes of the run, if it is a process of a tree.
pub(crate) fn pipes() -> Option<PageNet> {
    NETWORK.with_borrow(|n| n.as_ref().and_then(|n| n.pipes.clone()))
}

/// The table of the listeners of the run, for the section `listeners`.
#[cfg_attr(any(unix, windows), allow(dead_code))]
pub(crate) fn listeners() -> Option<PageNet> {
    NETWORK.with_borrow(|n| n.as_ref().and_then(|n| n.page.clone()))
}

/// Adds the section's capabilities to the `HostSet` of an isolate: a `Net` on the network of the
/// run, if it has the network inside the page or the connections outside it, and the mark of the
/// network inside the page, which sends the clients of the loopback URLs over the sockets.
pub(crate) fn install(host: &mut puy_host::HostSet) {
    let Some(network) = NETWORK.with_borrow(Clone::clone) else {
        return;
    };
    if network.page.is_some() {
        host.extras
            .insert(puy_stdlib_ext::puy_net_http_client::LoopbackNet);
    }
    if network.page.is_some() || network.outside {
        host.net = Some(Box::new(BrowserNet::new(
            network.page,
            network.outside,
            network.names,
        )));
    }
}

/// Adds the section's extensions to the runtime's set.
pub(crate) fn extend(set: puy_core::ext::ExtensionSet) -> puy_core::ext::ExtensionSet {
    set
}

/// The export the glue calls for its option `network` (`docs/spec/web.md` 3.1, 3.8): the bits of
/// what it has ([`LOOPBACK`], [`CONNECT`], [`RESOLVE`]). It makes no `HostSet`: the `HostSet` of
/// the run, made after it, reads it.
#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
#[unsafe(no_mangle)]
pub extern "C" fn puy_network(flags: u32) {
    set_network(flags);
}

/// The `Net` of an isolate: the network inside the page for the loopback addresses (and the
/// listeners), `network.connect` and `network.resolve` for the rest.
struct BrowserNet {
    page: Option<PageNet>,
    outside: bool,
    names: bool,
}

impl BrowserNet {
    fn new(page: Option<PageNet>, outside: bool, names: bool) -> BrowserNet {
        BrowserNet {
            page,
            outside,
            names,
        }
    }
}

impl Net for BrowserNet {
    fn tls(&mut self) -> Result<Arc<dyn TlsHost>, HostError> {
        Err(HostError::unsupported(NO_TLS))
    }

    /// A numeric address is itself, and `localhost` the loopback address of the page; the other
    /// names go to `network.resolve`.
    fn resolve(&mut self, host: &str) -> HostFuture<Vec<IpAddr>> {
        if let Ok(ip) = host.parse::<IpAddr>() {
            return ready(Ok(vec![ip]));
        }
        if self.page.is_some() && host.eq_ignore_ascii_case("localhost") {
            return ready(Ok(vec![IpAddr::V4(Ipv4Addr::LOCALHOST)]));
        }
        if self.names {
            return stream::resolve(host);
        }
        ready(Err(HostError::new(
            HostErrorKind::HostNotFound,
            format!("the name is not resolved in the browser: {host}"),
        )))
    }

    /// A loopback address reaches the listeners of the page; the others go to `network.connect`.
    fn tcp_connect(&mut self, to: SocketAddr) -> HostFuture<Box<dyn TcpStream>> {
        match &self.page {
            Some(page) if to.ip().is_loopback() => page.connect(&Key::Port(to.port()), to),
            _ if self.outside => stream::connect(to),
            _ => ready(Err(HostError::unsupported(OUTSIDE))),
        }
    }

    fn tcp_listen(&mut self, at: SocketAddr, _backlog: u32) -> HostFuture<Box<dyn TcpListener>> {
        match &self.page {
            Some(page) => {
                let listen = page.listen(Key::Port(at.port()), at);
                Box::pin(async move { Ok(Box::new(listen.await?) as Box<dyn TcpListener>) })
            }
            None => ready(Err(HostError::unsupported(NO_LISTEN))),
        }
    }

    fn take_passed_tcp_listeners(&mut self) -> Result<Vec<Box<dyn TcpListener>>, HostError> {
        Ok(match &self.page {
            Some(page) => crate::listeners::passed(page),
            None => Vec::new(),
        })
    }

    fn udp_bind(&mut self, _at: SocketAddr) -> Result<Box<dyn UdpSocket>, HostError> {
        Err(HostError::unsupported(NO_UDP))
    }

    fn unix_connect(&mut self, _path: &str) -> HostFuture<Box<dyn UnixStream>> {
        ready(Err(HostError::unsupported(NO_UNIX)))
    }

    fn unix_listen(
        &mut self,
        _path: &str,
        _backlog: u32,
    ) -> Result<Box<dyn UnixListener>, HostError> {
        Err(HostError::unsupported(NO_UNIX))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::task::{Context, Poll, Waker};

    fn addr(text: &str) -> SocketAddr {
        text.parse().expect("a socket address")
    }

    /// Whether a future waits (for the glue).
    fn waits<T>(f: &mut HostFuture<T>) -> bool {
        f.as_mut()
            .poll(&mut Context::from_waker(Waker::noop()))
            .is_pending()
    }

    /// The error of a future that ends at once.
    fn error<T>(mut f: HostFuture<T>) -> HostErrorKind {
        match f.as_mut().poll(&mut Context::from_waker(Waker::noop())) {
            Poll::Ready(Err(e)) => e.kind,
            Poll::Ready(Ok(_)) => panic!("the future succeeded"),
            Poll::Pending => panic!("the future waits"),
        }
    }

    // Without the network inside the page, every address goes to `network.connect` (the loopback
    // ones too), nothing listens, and only numeric addresses resolve without `network.resolve`.
    #[test]
    fn connect_only_goes_outside() {
        let mut net = BrowserNet::new(None, true, false);
        for (idx, to) in ["127.0.0.1:80", "[::1]:80", "192.0.2.10:7"]
            .into_iter()
            .enumerate()
        {
            assert!(waits(&mut net.tcp_connect(addr(to))), "{idx}");
        }
        assert_eq!(
            error(net.tcp_listen(addr("127.0.0.1:0"), 1)),
            HostErrorKind::Unsupported
        );
        assert_eq!(error(net.resolve("localhost")), HostErrorKind::HostNotFound);
        let mut with_names = BrowserNet::new(None, true, true);
        assert!(waits(&mut with_names.resolve("localhost")));
        assert!(waits(&mut with_names.resolve("example.com")));
    }

    // With the network inside the page, a loopback address stays in the page (refused without a
    // listener) and only the others go to `network.connect`; `localhost` is the page's.
    #[test]
    fn loopback_stays_in_the_page() {
        let page = PageNet::new(false);
        let mut net = BrowserNet::new(Some(page), true, true);
        assert_eq!(
            error(net.tcp_connect(addr("127.0.0.1:81"))),
            HostErrorKind::ConnectionRefused
        );
        assert!(waits(&mut net.tcp_connect(addr("192.0.2.10:7"))));
        let mut local = net.resolve("LocalHost");
        assert!(matches!(
            local.as_mut().poll(&mut Context::from_waker(Waker::noop())),
            Poll::Ready(Ok(ips)) if ips == [IpAddr::V4(Ipv4Addr::LOCALHOST)]
        ));
        assert!(waits(&mut net.resolve("example.com")));
        let mut page_only = BrowserNet::new(Some(PageNet::new(false)), false, false);
        assert_eq!(
            error(page_only.tcp_connect(addr("192.0.2.10:7"))),
            HostErrorKind::Unsupported
        );
        assert_eq!(
            error(page_only.resolve("example.com")),
            HostErrorKind::HostNotFound
        );
    }

    // The network of the run: a `Net` with the network inside the page or the connections
    // outside it, the mark of the page's loopback with the page only, nothing for `resolve` alone.
    #[test]
    fn what_the_bits_install() {
        use puy_stdlib_ext::puy_net_http_client::LoopbackNet;
        for (idx, (flags, net, mark)) in [
            (0, false, false),
            (RESOLVE, false, false),
            (CONNECT, true, false),
            (LOOPBACK, true, true),
            (LOOPBACK | CONNECT | RESOLVE, true, true),
            (TREE, false, false),
            (TREE | LOOPBACK, true, true),
        ]
        .into_iter()
        .enumerate()
        {
            set_network(flags);
            let mut host = puy_host::HostSet::empty();
            install(&mut host);
            assert_eq!(host.net.is_some(), net, "{idx}");
            assert_eq!(host.extras.get::<LoopbackNet>().is_some(), mark, "{idx}");
            assert_eq!(has_loopback(), mark, "{idx}");
            assert_eq!(pipes().is_some(), flags & TREE != 0, "{idx}");
        }
        NETWORK.set(None);
    }
}
