//! Real loopback TLS peers for the Pascal golden cases. No machine trust settings are modified.

use std::cell::RefCell;
use std::io::{ErrorKind, Read, Write};
use std::net::{IpAddr, SocketAddr, TcpListener, TcpStream};
use std::sync::{Arc, OnceLock};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use puy_host::{HostError, HostFuture, Net, TlsHost};
use rcgen::{
    BasicConstraints, Certificate, CertificateParams, DnType, ExtendedKeyUsagePurpose, IsCa,
    Issuer, KeyPair, KeyUsagePurpose, date_time_ymd,
};
use rustls::pki_types::{PrivatePkcs8KeyDer, UnixTime};
use rustls::{ServerConfig, ServerConnection, StreamOwned, crypto::ring, version};

// How long a test server waits on its peer (accepting, each blocking read and write) before it
// gives up and closes. A case's VM can stall for seconds on a loaded machine without its own
// deadlines noticing (a call that completes at once is not a wait), so a short limit lets the
// server close first and the case then fails on a write (M6-25). Only a broken case waits this long.
const TIMEOUT: Duration = Duration::from_secs(60);
const MONTH: Duration = Duration::from_secs(30 * 24 * 60 * 60);

struct Authority {
    issuer: Issuer<'static, KeyPair>,
    root: Vec<u8>,
    root_pem: String,
}

fn authority() -> &'static Authority {
    static CA: OnceLock<Authority> = OnceLock::new();
    CA.get_or_init(|| make_authority("Puy TLS test root"))
}

/// A CA that the test hosts do not trust unless a case adds it with `TTlsTrust`.
fn other_authority() -> &'static Authority {
    static CA: OnceLock<Authority> = OnceLock::new();
    CA.get_or_init(|| make_authority("Puy other TLS test root"))
}

fn make_authority(name: &str) -> Authority {
    let mut params = CertificateParams::default();
    params.distinguished_name.push(DnType::CommonName, name);
    params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
    params.key_usages = vec![KeyUsagePurpose::KeyCertSign, KeyUsagePurpose::CrlSign];
    let key = KeyPair::generate().expect("test CA key");
    let root = params.self_signed(&key).expect("test CA certificate");
    Authority {
        issuer: Issuer::new(params, key),
        root: root.der().to_vec(),
        root_pem: root.pem(),
    }
}

/// The native network with a TLS host whose OS store holds only the test CA. Each case has
/// a host of its own, so a case that changes the process-wide trust affects no other case.
pub(super) struct NetWithTestTrust(Box<dyn Net>, Arc<dyn TlsHost>);

impl NetWithTestTrust {
    pub(super) fn new(net: Box<dyn Net>) -> Self {
        let host = puy_runtime_native::test_tls_host(vec![authority().root.clone()])
            .expect("trust the test CA without modifying the machine store");
        Self(net, host)
    }
}

impl Net for NetWithTestTrust {
    fn tls(&mut self) -> Result<Arc<dyn TlsHost>, HostError> {
        Ok(Arc::clone(&self.1))
    }

    fn resolve(&mut self, host: &str) -> HostFuture<Vec<IpAddr>> {
        self.0.resolve(host)
    }

    fn tcp_connect(&mut self, to: SocketAddr) -> HostFuture<Box<dyn puy_host::TcpStream>> {
        self.0.tcp_connect(to)
    }

    fn tcp_listen(
        &mut self,
        at: SocketAddr,
        backlog: u32,
    ) -> HostFuture<Box<dyn puy_host::TcpListener>> {
        self.0.tcp_listen(at, backlog)
    }

    fn udp_bind(&mut self, at: SocketAddr) -> Result<Box<dyn puy_host::UdpSocket>, HostError> {
        self.0.udp_bind(at)
    }

    fn unix_connect(&mut self, path: &str) -> HostFuture<Box<dyn puy_host::UnixStream>> {
        self.0.unix_connect(path)
    }

    fn unix_listen(
        &mut self,
        path: &str,
        backlog: u32,
    ) -> Result<Box<dyn puy_host::UnixListener>, HostError> {
        self.0.unix_listen(path, backlog)
    }

    fn interfaces(&mut self) -> HostFuture<Vec<puy_host::NetworkInterface>> {
        self.0.interfaces()
    }
}

struct TestIdentity {
    certificate: Certificate,
    key: KeyPair,
}

fn issue_identity(ca: &Authority, mode: &str, usage: ExtendedKeyUsagePurpose) -> TestIdentity {
    let names = match (&usage, mode) {
        (ExtendedKeyUsagePurpose::ServerAuth, "wrong-name") => vec!["example.invalid".into()],
        (ExtendedKeyUsagePurpose::ServerAuth, _) => vec!["localhost".into(), "127.0.0.1".into()],
        _ => Vec::new(),
    };
    let mut params = CertificateParams::new(names).expect("test DNS and IP names");
    let name = if usage == ExtendedKeyUsagePurpose::ServerAuth {
        "Puy TLS test server"
    } else {
        "Puy TLS test client"
    };
    params.distinguished_name.push(DnType::CommonName, name);
    let now = date_time_ymd(1970, 1, 1) + Duration::from_secs(UnixTime::now().as_secs());
    (params.not_before, params.not_after) = match mode {
        "expired" => (now - 2 * MONTH, now - MONTH),
        "not-yet-valid" => (now + MONTH, now + 2 * MONTH),
        _ => (now - MONTH, now + MONTH),
    };
    params.key_usages = vec![KeyUsagePurpose::DigitalSignature];
    params.extended_key_usages = vec![usage];
    let key = KeyPair::generate().expect("test peer key");
    let certificate = params
        .signed_by(&key, &ca.issuer)
        .expect("test peer certificate");
    TestIdentity { certificate, key }
}

fn config(mode: &str) -> Arc<ServerConfig> {
    let untrusted;
    let ca = match mode {
        "untrusted" => {
            untrusted = make_authority("Puy untrusted TLS test root");
            &untrusted
        }
        "other-ca" => other_authority(),
        _ => authority(),
    };
    let TestIdentity { certificate, key } =
        issue_identity(ca, mode, ExtendedKeyUsagePurpose::ServerAuth);

    let tls12 = [&version::TLS12];
    let versions: &[_] = if mode == "tls12" {
        &tls12
    } else {
        rustls::DEFAULT_VERSIONS
    };
    let mut config = ServerConfig::builder_with_provider(Arc::new(ring::default_provider()))
        .with_protocol_versions(versions)
        .expect("ring supports the test protocol versions")
        .with_no_client_auth()
        .with_single_cert(
            vec![certificate.der().clone()],
            PrivatePkcs8KeyDer::from(key.serialize_der()).into(),
        )
        .expect("test server certificate and matching key");
    if mode == "alpn" {
        config.alpn_protocols = vec![b"h2".to_vec(), b"http/1.1".to_vec()];
    }
    Arc::new(config)
}

fn accept(listener: TcpListener) -> std::io::Result<TcpStream> {
    listener.set_nonblocking(true)?;
    let deadline = Instant::now() + TIMEOUT;
    loop {
        match listener.accept() {
            Ok((client, _)) => {
                client.set_nonblocking(false)?;
                client.set_read_timeout(Some(TIMEOUT))?;
                client.set_write_timeout(Some(TIMEOUT))?;
                return Ok(client);
            }
            Err(e) if e.kind() == ErrorKind::WouldBlock && Instant::now() < deadline => {
                thread::sleep(Duration::from_millis(1));
            }
            Err(e) => return Err(e),
        }
    }
}

/// The bytes a `records-<length>` server sends.
const RECORDS_TOTAL: usize = 300_000;

/// The plaintext length of each record that a `records-<length>` server sends.
fn record_length(mode: &str) -> Option<usize> {
    let length = mode.strip_prefix("records-")?.parse().ok()?;
    (1..=16384).contains(&length).then_some(length)
}

fn serve(listener: TcpListener, mode: &str, config: Arc<ServerConfig>) -> std::io::Result<bool> {
    let mut client = accept(listener)?;
    if mode == "silent" {
        // Hold the connection until the client gives up and closes it.
        std::io::copy(&mut client, &mut std::io::sink())?;
        return Ok(false);
    }
    if mode == "starttls" {
        let mut command = [0; 9];
        client.read_exact(&mut command)?;
        if command != *b"STARTTLS\n" {
            return Err(std::io::Error::new(
                ErrorKind::InvalidData,
                "wrong STARTTLS command",
            ));
        }
        client.write_all(b"OK\n")?;
    }

    let connection = ServerConnection::new(config).expect("test server configuration");
    let mut stream = StreamOwned::new(connection, client);
    if matches!(mode, "hello-close" | "hello-truncate") {
        stream.write_all(b"hello")?;
        if mode == "hello-close" {
            stream.conn.send_close_notify();
        }
        stream.flush()?;
        return Ok(false);
    }

    if let Some(length) = record_length(mode) {
        while stream.conn.is_handshaking() {
            stream.conn.complete_io(&mut stream.sock)?;
        }
        // One write is one record, whose payload is the bytes 0..=250 repeated.
        let payload: Vec<u8> = (0..=250).cycle().take(RECORDS_TOTAL).collect();
        let mut ciphertext = Vec::new();
        for record in payload.chunks(length) {
            stream.conn.writer().write_all(record)?;
            while stream.conn.wants_write() {
                stream.conn.write_tls(&mut ciphertext)?;
            }
        }
        // Send all the records at once, so that the client's reads of the socket are full ones.
        stream.sock.write_all(&ciphertext)?;
        stream.conn.send_close_notify();
        stream.flush()?;
    }

    let mut buf = [0; 4096];
    loop {
        // rustls returns EOF only after receiving close_notify. An unclean EOF is an error.
        let n = stream.read(&mut buf)?;
        if n == 0 {
            stream.conn.send_close_notify();
            let _ = stream.flush();
            return Ok(true);
        }
        stream.write_all(&buf[..n])?;
        stream.flush()?;
    }
}

type Servers = Vec<(u16, JoinHandle<std::io::Result<bool>>)>;

thread_local! {
    // The case's thread owns its servers; no two cases can claim the same result.
    static SERVERS: RefCell<Servers> = const { RefCell::new(Vec::new()) };
}

#[puy_ext::pascal_module(unit = "TestExt.Tls")]
pub(super) mod server_ext {
    use super::*;
    use puy_ext::prelude::*;

    #[pascal_function]
    pub fn start_tls_server(mode: String) -> Result<i32, PasError> {
        if !matches!(
            mode.as_str(),
            "echo"
                | "expired"
                | "not-yet-valid"
                | "wrong-name"
                | "untrusted"
                | "other-ca"
                | "tls12"
                | "alpn"
                | "hello-close"
                | "hello-truncate"
                | "silent"
                | "starttls"
        ) && record_length(&mode).is_none()
        {
            return Err(PasError::argument(format!(
                "unknown test TLS server mode: {mode}"
            )));
        }
        let listener = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0)).map_err(io_error)?;
        let port = listener.local_addr().map_err(io_error)?.port();
        let config = config(&mode);
        let server = thread::spawn(move || serve(listener, &mode, config));
        SERVERS.with_borrow_mut(|servers| servers.push((port, server)));
        Ok(i32::from(port))
    }

    #[pascal_function]
    pub fn tls_server_saw_close_notify(port: i32) -> Result<bool, PasError> {
        let server = SERVERS
            .with_borrow_mut(|servers| {
                servers
                    .iter()
                    .position(|(p, _)| i32::from(*p) == port)
                    .map(|index| servers.swap_remove(index).1)
            })
            .ok_or_else(|| PasError::argument("no such test TLS server"))?;
        server
            .join()
            .expect("test TLS server did not panic")
            .map_err(io_error)
    }

    /// The PEM certificate of the test CA (`default`) or of the other CA (`other`).
    #[pascal_function]
    pub fn tls_test_root_pem(name: String) -> Result<String, PasError> {
        Ok(named_authority(&name)?.root_pem.clone())
    }

    #[pascal_function]
    pub fn tls_test_certificate_pem(name: &str) -> Result<String, PasError> {
        Ok(named_identity(name)?.certificate.pem())
    }

    #[pascal_function]
    pub fn tls_test_private_key_pem(name: &str) -> Result<String, PasError> {
        Ok(named_identity(name)?.key.serialize_pem())
    }

    fn named_identity(name: &str) -> Result<&'static TestIdentity, PasError> {
        use ExtendedKeyUsagePurpose::{ClientAuth, ServerAuth};

        static SERVER: OnceLock<TestIdentity> = OnceLock::new();
        static CLIENT: OnceLock<TestIdentity> = OnceLock::new();
        static OTHER_CLIENT: OnceLock<TestIdentity> = OnceLock::new();
        static EXPIRED_CLIENT: OnceLock<TestIdentity> = OnceLock::new();
        let (slot, ca, mode, usage) = match name {
            "server" => (&SERVER, authority(), "echo", ServerAuth),
            "client" => (&CLIENT, authority(), "echo", ClientAuth),
            "client-other-ca" => (&OTHER_CLIENT, other_authority(), "echo", ClientAuth),
            "client-expired" => (&EXPIRED_CLIENT, authority(), "expired", ClientAuth),
            _ => {
                return Err(PasError::argument(format!(
                    "unknown test certificate: {name}"
                )));
            }
        };
        Ok(slot.get_or_init(|| issue_identity(ca, mode, usage)))
    }

    /// The SHA-256 of the DER certificate of a test CA, or of its SubjectPublicKeyInfo.
    #[pascal_function]
    pub fn tls_test_root_sha256(name: String, public_key: bool) -> Result<String, PasError> {
        let authority = named_authority(&name)?;
        Ok(if public_key {
            sha256_hex(rcgen::PublicKeyData::subject_public_key_info(
                authority.issuer.key(),
            ))
        } else {
            sha256_hex(authority.root.clone())
        })
    }

    fn sha256_hex(bytes: impl AsRef<[u8]>) -> String {
        ::ring::digest::digest(&::ring::digest::SHA256, bytes.as_ref())
            .as_ref()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect()
    }

    fn named_authority(name: &str) -> Result<&'static Authority, PasError> {
        match name {
            "default" => Ok(authority()),
            "other" => Ok(other_authority()),
            _ => Err(PasError::argument(format!("unknown test CA: {name}"))),
        }
    }

    fn io_error(error: std::io::Error) -> PasError {
        PasError::new("Exception", format!("test TLS server: {error}"))
    }
}
