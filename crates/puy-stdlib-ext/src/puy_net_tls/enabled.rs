use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::future::Future;
use std::io::{BufRead, ErrorKind, Read, Write};
use std::rc::Rc;
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::task::{Context, Poll, Waker};

use puy_ext::{
    CallCtx, ClientVerification, ExtWarning, HostErrorKind, PasError, PasObj, PollHandle,
    PollSource as HostPollSource, Readiness, ServerVerification, TlsFailure, TlsHost, TlsTrustReplace,
    TlsTrustSettings, TlsVerifyError,
};
use puy_tls_roots::blocklist::parse_fingerprint;
use puy_tls_roots::pem;
use rustls::client::ResolvesClientCert;
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::{
    CryptoProvider, ring, verify_tls12_signature, verify_tls13_signature,
};
use rustls::sign::{CertifiedKey, SingleCertAndKey};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::server::danger::{ClientCertVerified, ClientCertVerifier};
use rustls::{
    CertificateError, ClientConfig, ClientConnection, Connection as RustlsConnection,
    DigitallySignedStruct, DistinguishedName, Error, ProtocolVersion, ServerConfig,
    ServerConnection, SignatureScheme, SupportedProtocolVersion, client::Resumption, version,
};

use super::native::{Failure, PollSource, TrustData};

struct Verifier {
    host: Option<Weak<dyn TlsHost>>,
    /// The effective trust settings of the connections that use this verifier.
    trust: Arc<TlsTrustSettings>,
}

impl std::fmt::Debug for Verifier {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Verifier").field("verifies", &self.host.is_some()).finish()
    }
}

fn provider() -> &'static Arc<CryptoProvider> {
    static PROVIDER: OnceLock<Arc<CryptoProvider>> = OnceLock::new();
    PROVIDER.get_or_init(|| Arc::new(ring::default_provider()))
}

fn versions(tls13_only: bool) -> &'static [&'static SupportedProtocolVersion] {
    static TLS13_ONLY: [&SupportedProtocolVersion; 1] = [&version::TLS13];
    if tls13_only { &TLS13_ONLY } else { rustls::DEFAULT_VERSIONS }
}

/// The most bytes the encoded ALPN list may take: a length byte plus the UTF-8 text per name.
const ALPN_LIST_LIMIT: usize = 4096;

fn check_alpn(alpn: &[String], options: &str) -> Result<(), PasError> {
    if alpn.iter().any(|p| p.is_empty() || p.len() > 255) {
        return Err(PasError::argument(format!(
            "{options}.Alpn: a protocol name must be 1 to 255 bytes"
        )));
    }
    if alpn.iter().map(|p| 1 + p.len()).sum::<usize>() > ALPN_LIST_LIMIT {
        return Err(PasError::argument(format!(
            "{options}.Alpn: the protocol names must be at most {ALPN_LIST_LIMIT} bytes in all"
        )));
    }
    Ok(())
}

fn certified_key(certificate_pem: &str, private_key_pem: &str, client: bool) -> Result<CertifiedKey, PasError> {
    let (certificate_field, key_field) = if client {
        ("TTlsClientOptions.ClientCertificatePem", "TTlsClientOptions.ClientPrivateKeyPem")
    } else {
        ("TTlsServerOptions.CertificatePem", "TTlsServerOptions.PrivateKeyPem")
    };
    let certificates = pem::certificates(certificate_pem)
        .map_err(|error| PasError::argument(format!("{certificate_field}: {error}")))?;
    let key = pem::private_key(private_key_pem)
        .map_err(|error| PasError::argument(format!("{key_field}: {error}")))?;
    CertifiedKey::from_der(certificates.into_iter().map(CertificateDer::from).collect(), key, provider())
        .map_err(|error| {
            let detail = match error {
                Error::InconsistentKeys(_) => "the private key does not match the certificate",
                _ => "the private key is not supported: use RSA of 2048 bits or more, ECDSA P-256 or P-384, or Ed25519",
            };
            PasError::argument(format!("{key_field}: {detail}"))
        })
}

/// The verifier of a new connection. `trust` is the connection's own `TTlsTrust`, if any.
fn verifier(host: Option<&Arc<dyn TlsHost>>, trust: Option<&mut Trust>) -> Arc<Verifier> {
    static VERIFIED: Mutex<Vec<Arc<Verifier>>> = Mutex::new(Vec::new());
    static UNVERIFIED: OnceLock<Arc<Verifier>> = OnceLock::new();

    let Some(host) = host else {
        return Arc::clone(UNVERIFIED.get_or_init(|| {
            Arc::new(Verifier { host: None, trust: Arc::default() })
        }));
    };
    let process = host.default_trust();
    if let Some(trust) = trust {
        // A verifier of its own: a session resumes only with the verifier that checked it.
        return Arc::new(Verifier {
            host: Some(Arc::downgrade(host)),
            trust: trust.layered(&process),
        });
    }

    // rustls resumes only when the verifier and client identity are pointer-identical. Keep
    // one verifier per trust host and process-wide setting (`docs/design/net.md` 12.8), and
    // never use it for a connection bypassing verification. A replaced setting is dropped
    // here; open connections keep their verifier.
    let mut verified = VERIFIED.lock().expect("verifier cache lock");
    verified.retain(|v| {
        v.host.as_ref().and_then(Weak::upgrade).is_some_and(|h| {
            !Arc::ptr_eq(&h, host) || Arc::ptr_eq(&v.trust, &process)
        })
    });
    let weak = Arc::downgrade(host);
    if let Some(existing) = verified.iter().find(|v| {
        v.host.as_ref().is_some_and(|h| h.ptr_eq(&weak))
    }) {
        return Arc::clone(existing);
    }
    let new = Arc::new(Verifier { host: Some(weak), trust: process });
    verified.push(Arc::clone(&new));
    new
}

/// The process's TLS host, or the error of a host without one.
fn tls_host(ctx: &mut CallCtx<'_>) -> Result<Arc<dyn TlsHost>, PasError> {
    let unsupported = || PasError::new("ENotSupportedException", "TLS is not available on this host");
    ctx.host().net.as_mut().ok_or_else(unsupported)?.tls().map_err(|e| {
        if e.kind == HostErrorKind::Unsupported {
            unsupported()
        } else {
            PasError::from(e)
        }
    })
}

/// The settings of a `TTlsTrust`, copied when changed after being shared.
#[derive(Default)]
pub(super) struct Trust {
    settings: Arc<TlsTrustSettings>,
    /// The process-wide settings these were last layered on, and the result. Reusing the
    /// same `Arc` lets the host reuse the trust anchors it derived from it.
    layered: Option<(Weak<TlsTrustSettings>, Arc<TlsTrustSettings>)>,
}

impl Trust {
    pub(super) fn load_default(ctx: &mut CallCtx<'_>) -> Result<Self, PasError> {
        Ok(Self { settings: tls_host(ctx)?.default_trust(), layered: None })
    }

    /// The settings to change, after which the layered settings are made again.
    fn settings_mut(&mut self) -> &mut TlsTrustSettings {
        self.layered = None;
        Arc::make_mut(&mut self.settings)
    }

    /// These settings on top of `process`, reused while neither changes.
    fn layered(&mut self, process: &Arc<TlsTrustSettings>) -> Arc<TlsTrustSettings> {
        if let Some((base, layered)) = &self.layered
            && base.as_ptr() == Arc::as_ptr(process)
        {
            return Arc::clone(layered);
        }
        let layered = Arc::new(process.layered(&self.settings));
        self.layered = Some((Arc::downgrade(process), Arc::clone(&layered)));
        layered
    }

    pub(super) fn store_default(&self, ctx: &mut CallCtx<'_>) -> Result<(), PasError> {
        tls_host(ctx)?.set_default_trust(TlsTrustSettings::clone(&self.settings));
        Ok(())
    }

    fn certificates(method: &str, pem: &str) -> Result<Vec<Vec<u8>>, PasError> {
        puy_tls_roots::pem::certificates(pem)
            .map_err(|e| PasError::argument(format!("TTlsTrust.{method}: {e}")))
    }

    pub(super) fn add_certificates(&mut self, pem: &str) -> Result<(), PasError> {
        let certificates = Self::certificates("AddCertificates", pem)?;
        self.settings_mut().added.extend(certificates);
        Ok(())
    }

    pub(super) fn exclude(&mut self, sha256: &str, public_key: bool) -> Result<(), PasError> {
        let method = if public_key { "ExcludePublicKey" } else { "ExcludeCertificate" };
        let hash = parse_fingerprint(sha256).ok_or_else(|| {
            PasError::argument(format!("TTlsTrust.{method}: `{sha256}` is not a SHA-256 in hex"))
        })?;
        let settings = self.settings_mut();
        let list = if public_key {
            &mut settings.excluded_public_keys
        } else {
            &mut settings.excluded_certificates
        };
        if !list.contains(&hash) {
            list.push(hash);
        }
        Ok(())
    }

    pub(super) fn replace_with(&mut self, pem: &str) -> Result<(), PasError> {
        let certificates = Self::certificates("ReplaceWith", pem)?;
        self.settings_mut().replace = Some(TlsTrustReplace::Certificates(certificates));
        Ok(())
    }

    pub(super) fn replace_with_bundled(&mut self) -> Result<(), PasError> {
        self.settings_mut().replace = Some(TlsTrustReplace::Bundled);
        Ok(())
    }
}

#[derive(Debug)]
struct VerificationError(TlsVerifyError);

impl std::fmt::Display for VerificationError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0.message)
    }
}

impl std::error::Error for VerificationError {}

fn verification_error(error: TlsVerifyError) -> Error {
    Error::InvalidCertificate(CertificateError::Other(rustls::OtherError(Arc::new(
        VerificationError(error),
    ))))
}

impl ServerCertVerifier for Verifier {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        intermediates: &[CertificateDer<'_>],
        server_name: &ServerName<'_>,
        ocsp_response: &[u8],
        now: UnixTime,
    ) -> Result<ServerCertVerified, Error> {
        if let Some(host) = &self.host {
            let host = host.upgrade().expect("the TLS connection owns its trust host");
            let intermediates: Vec<_> = intermediates.iter().map(AsRef::as_ref).collect();
            host.verify_server(&ServerVerification {
                end_entity: end_entity.as_ref(),
                intermediates: &intermediates,
                server_name: &server_name.to_str(),
                ocsp_response,
                now_unix_secs: now.as_secs(),
                trust: &self.trust,
            })
            .map_err(verification_error)?;
        }
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        verify_tls12_signature(message, cert, dss, &provider().signature_verification_algorithms)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        verify_tls13_signature(message, cert, dss, &provider().signature_verification_algorithms)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        provider().signature_verification_algorithms.supported_schemes()
    }
}

struct ClientVerifier {
    host: Weak<dyn TlsHost>,
    trust: Arc<TlsTrustSettings>,
    required: bool,
}

impl std::fmt::Debug for ClientVerifier {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ClientVerifier").field("required", &self.required).finish_non_exhaustive()
    }
}

impl ClientCertVerifier for ClientVerifier {
    fn client_auth_mandatory(&self) -> bool {
        self.required
    }

    fn root_hint_subjects(&self) -> &[DistinguishedName] {
        // Let clients offer their configured certificate even if they lack the complete chain.
        &[]
    }

    fn verify_client_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        intermediates: &[CertificateDer<'_>],
        now: UnixTime,
    ) -> Result<ClientCertVerified, Error> {
        let host = self.host.upgrade().expect("the TLS connection owns its trust host");
        let intermediates: Vec<_> = intermediates.iter().map(AsRef::as_ref).collect();
        host.verify_client(&ClientVerification {
            end_entity: end_entity.as_ref(),
            intermediates: &intermediates,
            now_unix_secs: now.as_secs(),
            trust: &self.trust,
        })
        .map_err(verification_error)?;
        Ok(ClientCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        verify_tls12_signature(message, cert, dss, &provider().signature_verification_algorithms)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        verify_tls13_signature(message, cert, dss, &provider().signature_verification_algorithms)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        provider().signature_verification_algorithms.supported_schemes()
    }
}

pub(super) struct ClientOptions<'a> {
    pub server_name: &'a str,
    pub alpn: Vec<String>,
    pub tls13_only: bool,
    pub accept_any: bool,
    pub trust: Option<PasObj<TrustData>>,
    pub certificate_pem: &'a str,
    pub private_key_pem: &'a str,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ClientAuth {
    None,
    Optional,
    Required,
}

#[derive(Clone, PartialEq, Eq)]
struct ServerOptions {
    certificate_pem: String,
    private_key_pem: String,
    alpn: Vec<String>,
    tls13_only: bool,
    client_auth: ClientAuth,
    trust: Option<Arc<TlsTrustSettings>>,
}

struct CachedServerConfig {
    options: ServerOptions,
    process: Option<Arc<TlsTrustSettings>>,
    host: Option<Weak<dyn TlsHost>>,
    config: Arc<ServerConfig>,
}

struct ServerSetup {
    config: Arc<ServerConfig>,
    host: Option<Arc<dyn TlsHost>>,
}

const SERVER_CONFIG_CACHE_SIZE: usize = 16;

thread_local! {
    // The isolate runs on its creating thread. Newest entry goes at the end.
    static SERVER_CONFIGS: RefCell<Vec<CachedServerConfig>> = const { RefCell::new(Vec::new()) };
}

fn explicit_client_trust(
    trust: Option<&TlsTrustSettings>,
    process: &TlsTrustSettings,
) -> Result<Arc<TlsTrustSettings>, PasError> {
    let trust = trust.ok_or_else(|| {
        PasError::argument("TTlsServerOptions.ClientTrust must not be nil when ClientAuth is not None")
    })?;
    let replaced = match &trust.replace {
        Some(TlsTrustReplace::Certificates(certificates)) => certificates.as_slice(),
        Some(TlsTrustReplace::Bundled) => return Err(PasError::argument(
            "TTlsServerOptions.ClientTrust cannot use the bundled roots",
        )),
        None => &[],
    };
    let roots: Vec<_> = replaced.iter().chain(&trust.added).cloned().collect();
    if roots.is_empty() {
        return Err(PasError::argument("TTlsServerOptions.ClientTrust has no certificates to trust"));
    }
    let explicit = TlsTrustSettings {
        added: Vec::new(),
        excluded_certificates: trust.excluded_certificates.clone(),
        excluded_public_keys: trust.excluded_public_keys.clone(),
        replace: Some(TlsTrustReplace::Certificates(roots)),
    };
    Ok(Arc::new(process.layered(&explicit)))
}

fn server_config(
    options: ServerOptions,
    host: Result<Arc<dyn TlsHost>, PasError>,
) -> Result<ServerSetup, PasError> {
    let process = host.as_ref().ok().map(|host| host.default_trust());
    let weak_host = host.as_ref().ok().map(Arc::downgrade);
    let cached = SERVER_CONFIGS.with_borrow_mut(|cache| {
        let index = cache.iter().position(|entry| {
            let same_process = match (&entry.process, &process) {
                (Some(a), Some(b)) => Arc::ptr_eq(a, b),
                (None, None) => true,
                _ => false,
            };
            let same_host = match (&entry.host, &weak_host) {
                (Some(a), Some(b)) => Weak::ptr_eq(a, b),
                (None, None) => true,
                _ => false,
            };
            same_process && same_host && entry.options == options
        })?;
        let entry = cache.remove(index);
        let config = Arc::clone(&entry.config);
        cache.push(entry);
        Some(config)
    });
    if let Some(config) = cached {
        return Ok(ServerSetup { config, host: host.ok() });
    }

    let key = certified_key(&options.certificate_pem, &options.private_key_pem, false)?;
    let client_trust = if options.client_auth == ClientAuth::None {
        None
    } else {
        Some(explicit_client_trust(
            options.trust.as_deref(),
            process.as_deref().unwrap_or(&TlsTrustSettings::default()),
        )?)
    };
    check_alpn(&options.alpn, "TTlsServerOptions")?;
    let builder = ServerConfig::builder_with_provider(Arc::clone(provider()))
        .with_protocol_versions(versions(options.tls13_only))
        .expect("ring supports TLS 1.2 and TLS 1.3");
    let (builder, host) = if let Some(trust) = client_trust {
        let host = host?;
        let verifier = ClientVerifier {
            host: Arc::downgrade(&host),
            trust,
            required: options.client_auth == ClientAuth::Required,
        };
        (builder.with_client_cert_verifier(Arc::new(verifier)), Some(host))
    } else {
        (builder.with_no_client_auth(), host.ok())
    };
    let mut config = builder.with_cert_resolver(Arc::new(SingleCertAndKey::from(key)));
    config.alpn_protocols = options.alpn.iter().map(|p| p.as_bytes().to_vec()).collect();
    let config = Arc::new(config);
    SERVER_CONFIGS.with_borrow_mut(|cache| {
        if cache.len() == SERVER_CONFIG_CACHE_SIZE {
            cache.remove(0);
        }
        cache.push(CachedServerConfig { options, process, host: weak_host, config: Arc::clone(&config) });
    });
    Ok(ServerSetup { config, host })
}

struct Connection {
    tls: RustlsConnection,
    /// Plaintext moved out of rustls to make room for more. It precedes what rustls still holds.
    plaintext: VecDeque<u8>,
    // Kept with the connection even while it runs on the worker pool.
    _host: Option<Arc<dyn TlsHost>>,
    peer_closed: bool,
    peer_name: String,
}

pub(super) struct Session {
    connection: Rc<RefCell<Option<Connection>>>,
    /// Closes the poll sources of the stream when the TLS side closes, even if the transport
    /// stays open.
    poll_gate: Rc<PollGate>,
}

/// Whether a TLS stream is closed, as its poll sources see it, and the waits to wake when
/// it closes.
#[derive(Default)]
struct PollGate {
    closed: Cell<bool>,
    wakers: RefCell<Vec<Waker>>,
}

impl PollGate {
    fn close(&self) {
        self.closed.set(true);
        for waker in self.wakers.take() {
            waker.wake();
        }
    }

    /// Keeps the waker of `cx` until the stream closes (one per task).
    fn keep(&self, cx: &Context<'_>) {
        let mut wakers = self.wakers.borrow_mut();
        if !wakers.iter().any(|waker| waker.will_wake(cx.waker())) {
            wakers.push(cx.waker().clone());
        }
    }
}

/// The poll source of the transport under a TLS stream, closed once the stream closes: a
/// `TPoll` then returns it with all its events and drops it, as for any closed handle.
/// A wait learns of the TLS side closing through `poll_closed` (and takes its waker back with
/// `forget_closed`); `poll_ready` keeps no waker on the gate, so ended waits leave nothing.
struct GatedPollSource {
    inner: Rc<dyn HostPollSource>,
    gate: Rc<PollGate>,
}

impl HostPollSource for GatedPollSource {
    fn is_closed(&self) -> bool {
        self.gate.closed.get() || self.inner.is_closed()
    }

    fn poll_ready(&self, cx: &mut Context<'_>, wanted: Readiness) -> Poll<Readiness> {
        if self.gate.closed.get() {
            return Poll::Ready(wanted);
        }
        // The wait learns of the TLS side closing through poll_closed, which it takes back.
        self.inner.poll_ready(cx, wanted)
    }

    fn poll_handle(&self) -> Option<PollHandle> {
        if self.gate.closed.get() { None } else { self.inner.poll_handle() }
    }

    fn poll_closed(&self, cx: &mut Context<'_>) -> Poll<()> {
        if self.gate.closed.get() {
            return Poll::Ready(());
        }
        let closed = self.inner.poll_closed(cx);
        if closed.is_pending() {
            self.gate.keep(cx);
        }
        closed
    }

    fn forget_closed(&self, waker: &Waker) {
        self.gate.wakers.borrow_mut().retain(|kept| !kept.will_wake(waker));
        self.inner.forget_closed(waker);
    }
}

const BROKEN: &str = "the stream is broken: an operation on it was abandoned";

impl Session {
    pub(super) fn new_client(
        ctx: &mut CallCtx<'_>,
        options: ClientOptions<'_>,
    ) -> Result<Self, PasError> {
        static RESUMPTION: OnceLock<Resumption> = OnceLock::new();
        static NO_CLIENT_AUTH: OnceLock<Arc<dyn ResolvesClientCert>> = OnceLock::new();

        let ClientOptions {
            server_name, alpn, tls13_only, accept_any, trust, certificate_pem, private_key_pem,
        } = options;
        if server_name.is_empty() {
            return Err(PasError::argument("TTlsClientOptions.ServerName must not be empty"));
        }
        check_alpn(&alpn, "TTlsClientOptions")?;
        let name = ServerName::try_from(server_name.to_owned()).map_err(|_| {
            PasError::argument("TTlsClientOptions.ServerName must be a DNS name or IP address")
        })?;
        let key = match (certificate_pem.is_empty(), private_key_pem.is_empty()) {
            (true, true) => None,
            (false, false) => Some(certified_key(certificate_pem, private_key_pem, true)?),
            _ => return Err(PasError::argument(
                "TTlsClientOptions: ClientCertificatePem and ClientPrivateKeyPem must be set together",
            )),
        };
        let host = if accept_any { None } else { Some(tls_host(ctx)?) };
        let mut trust = match &trust {
            Some(trust) if !accept_any => Some(trust.borrow_mut()?),
            _ => None,
        };
        let builder = ClientConfig::builder_with_provider(Arc::clone(provider()))
            .with_protocol_versions(versions(tls13_only))
            .expect("ring supports TLS 1.2 and TLS 1.3")
            .dangerous()
            .with_custom_certificate_verifier(verifier(host.as_ref(), trust.as_deref_mut().map(|t| &mut t.inner)));
        let mut config = if let Some(key) = key {
            builder.with_client_cert_resolver(Arc::new(SingleCertAndKey::from(key)))
        } else {
            let mut config = builder.with_no_client_auth();
            config.client_auth_cert_resolver = Arc::clone(
                NO_CLIENT_AUTH.get_or_init(|| Arc::clone(&config.client_auth_cert_resolver))
            );
            config.resumption = RESUMPTION.get_or_init(|| Resumption::in_memory_sessions(256)).clone();
            config
        };
        config.alpn_protocols = alpn.into_iter().map(String::into_bytes).collect();
        let tls = ClientConnection::new(Arc::new(config), name).map_err(|e| {
            PasError::argument(format!("cannot initialize the TLS session: {e}"))
        })?;
        if accept_any {
            ctx.runtime_warning(ExtWarning::TlsVerificationDisabled {
                server_name: server_name.into(),
            });
        }
        Ok(Self::new(RustlsConnection::Client(tls), host, server_name))
    }

    pub(super) fn new_server(
        ctx: &mut CallCtx<'_>,
        certificate_pem: String,
        private_key_pem: String,
        alpn: Vec<String>,
        tls13_only: bool,
        client_auth: i32,
        trust: Option<PasObj<TrustData>>,
    ) -> Result<Self, PasError> {
        let client_auth = match client_auth {
            0 => ClientAuth::None,
            1 => ClientAuth::Optional,
            2 => ClientAuth::Required,
            _ => return Err(PasError::argument("TTlsServerOptions.ClientAuth is invalid")),
        };
        let trust = match trust {
            Some(trust) if client_auth != ClientAuth::None => Some(Arc::clone(&trust.borrow()?.inner.settings)),
            _ => None,
        };
        let options = ServerOptions { certificate_pem, private_key_pem, alpn, tls13_only, client_auth, trust };
        let ServerSetup { config, host } = server_config(options, tls_host(ctx))?;
        let tls = ServerConnection::new(config).map_err(|e| {
            PasError::argument(format!("cannot initialize the TLS session: {e}"))
        })?;
        Ok(Self::new(RustlsConnection::Server(tls), host, "a client"))
    }

    fn new(tls: RustlsConnection, host: Option<Arc<dyn TlsHost>>, peer_name: &str) -> Self {
        Self {
            connection: Rc::new(RefCell::new(Some(Connection {
                tls,
                plaintext: VecDeque::new(),
                _host: host,
                peer_closed: false,
                peer_name: peer_name.into(),
            }))),
            poll_gate: Rc::default(),
        }
    }

    fn with<T>(&self, f: impl FnOnce(&mut Connection) -> Result<T, PasError>) -> Result<T, PasError> {
        f(self.connection.borrow_mut().as_mut().ok_or_else(|| PasError::new("EStreamError", BROKEN))?)
    }

    pub(super) fn receive(
        &self,
        ctx: &mut CallCtx<'_>,
        bytes: &[u8],
        count: i32,
    ) -> impl Future<Output = Result<Failure, PasError>> + 'static {
        let received = part(bytes, 0, count);
        let connection = Rc::clone(&self.connection);
        // Do the steady-state work immediately and avoid a copy of its ciphertext.
        let mut immediate = None;
        let mut pending = None;
        match (received, self.handshaking()) {
            (Ok(bytes), Ok(true)) => {
                let mut tls = self.connection.borrow_mut().take().expect("a handshaking connection");
                let bytes = bytes.to_vec();
                pending = Some(ctx.offload(move || {
                    let failure = tls.receive(&bytes);
                    (tls, failure)
                }));
            }
            (Ok(bytes), Ok(false)) => immediate = Some(self.with(|c| Ok(c.receive(bytes)))),
            (Err(error), _) | (_, Err(error)) => immediate = Some(Err(error)),
        }
        async move {
            if let Some(pending) = pending {
                let (tls, failure) = pending.await?;
                *connection.borrow_mut() = Some(tls);
                Ok(failure)
            } else {
                immediate.expect("synchronous TLS operation finished")
            }
        }
    }

    pub(super) fn outgoing(&self) -> Result<Vec<u8>, PasError> {
        self.with(|c| {
            let mut bytes = Vec::new();
            while c.tls.wants_write() {
                c.tls.write_tls(&mut bytes).map_err(stream_error)?;
            }
            Ok(bytes)
        })
    }

    pub(super) fn read_plaintext(&self, count: i32) -> Result<Vec<u8>, PasError> {
        self.with(|c| {
            let count = usize::try_from(count).map_err(|_| PasError::range_error("negative TLS read length"))?;
            // At most one record's worth is copied to Pascal per call.
            let mut bytes = vec![0; count.min(16 * 1024)];
            let taken = c.plaintext.len().min(bytes.len());
            c.plaintext.read_exact(&mut bytes[..taken]).map_err(stream_error)?;
            if c.plaintext.is_empty() {
                // An idle connection keeps no buffer.
                c.plaintext = VecDeque::new();
            }
            match c.tls.reader().read(&mut bytes[taken..]) {
                Ok(n) => bytes.truncate(taken + n),
                // The next call reports an error that follows plaintext.
                Err(e) if taken > 0 || e.kind() == ErrorKind::WouldBlock => bytes.truncate(taken),
                Err(e) => return Err(stream_error(e)),
            }
            Ok(bytes)
        })
    }

    pub(super) fn write_plaintext(&self, bytes: &[u8], offset: i32, count: i32) -> Result<i32, PasError> {
        let bytes = part(bytes, offset, count)?;
        self.with(|c| {
            let n = c.tls.writer().write(bytes).map_err(stream_error)?;
            Ok(i32::try_from(n).expect("bounded by the Integer count"))
        })
    }

    pub(super) fn send_close_notify(&self) -> Result<(), PasError> {
        self.with(|c| {
            c.tls.send_close_notify();
            Ok(())
        })
    }

    pub(super) fn handshaking(&self) -> Result<bool, PasError> {
        self.with(|c| Ok(c.tls.is_handshaking()))
    }

    pub(super) fn has_pending_read(&self) -> Result<bool, PasError> {
        // A handshake running on the worker pool has no plaintext yet.
        let mut connection = self.connection.borrow_mut();
        let Some(c) = connection.as_mut() else {
            return Ok(false);
        };
        if !c.plaintext.is_empty() {
            return Ok(true);
        }
        match c.tls.reader().fill_buf() {
            // Plaintext, or an empty buffer at the peer's close_notify.
            Ok(_) => Ok(true),
            Err(e) if e.kind() == ErrorKind::WouldBlock => Ok(false),
            // rustls never sees the transport's EOF (Pascal reports Truncated itself), so this
            // is another failure: the next read reports it without waiting.
            Err(_) => Ok(true),
        }
    }

    pub(super) fn poll_source(&self, inner: &PollSource) -> PollSource {
        let gate = Rc::clone(&self.poll_gate);
        inner.wrap(|inner| Rc::new(GatedPollSource { inner, gate }))
    }

    pub(super) fn close_poll(&self) {
        self.poll_gate.close();
    }

    pub(super) fn peer_closed(&self) -> Result<bool, PasError> {
        self.with(|c| Ok(c.peer_closed))
    }

    pub(super) fn protocol_version(&self) -> Result<i32, PasError> {
        self.with(|c| match c.tls.protocol_version() {
            Some(ProtocolVersion::TLSv1_2) => Ok(0),
            Some(ProtocolVersion::TLSv1_3) => Ok(1),
            _ => Err(PasError::new("EStreamError", "no TLS protocol version was negotiated")),
        })
    }

    pub(super) fn cipher_suite(&self) -> Result<String, PasError> {
        self.with(|c| {
            let name = c.tls.negotiated_cipher_suite()
                .and_then(|suite| suite.suite().as_str())
                .ok_or_else(|| PasError::new("EStreamError", "no TLS cipher suite was negotiated"))?;
            Ok(name.strip_prefix("TLS13_").map_or_else(|| name.into(), |s| format!("TLS_{s}")))
        })
    }

    pub(super) fn negotiated_alpn(&self) -> Result<String, PasError> {
        self.with(|c| {
            Ok(c.tls.alpn_protocol().map_or_else(String::new, |p| String::from_utf8_lossy(p).into_owned()))
        })
    }

    pub(super) fn peer_certificates(&self) -> Result<Vec<Vec<u8>>, PasError> {
        self.with(|c| {
            Ok(c.tls.peer_certificates().unwrap_or_default().iter().map(|p| p.to_vec()).collect())
        })
    }
}

fn part(bytes: &[u8], offset: i32, count: i32) -> Result<&[u8], PasError> {
    usize::try_from(offset).ok()
        .zip(usize::try_from(count).ok())
        .and_then(|(offset, count)| bytes.get(offset..offset.checked_add(count)?))
        .ok_or_else(|| PasError::range_error("TLS byte range is out of bounds"))
}

fn stream_error(error: std::io::Error) -> PasError {
    PasError::new("EStreamError", error.to_string())
}

impl Connection {
    fn receive(&mut self, mut bytes: &[u8]) -> Failure {
        while !bytes.is_empty() && !self.peer_closed {
            // rustls refuses more ciphertext while it holds over 16 KiB of plaintext. One call can
            // pass that: `bytes` completes a record of which rustls already holds the first part.
            self.take_plaintext();
            if let Err(error) = self.tls.read_tls(&mut bytes) {
                return Failure::new(ErrorReason::ProtocolError, error.to_string());
            }
            match self.tls.process_new_packets() {
                Ok(state) => self.peer_closed = state.peer_has_closed(),
                Err(Error::NoCertificatesPresented) if matches!(self.tls, RustlsConnection::Server(_)) => {
                    return Failure::new(ErrorReason::BadCertificate, "the client sent no certificate");
                }
                Err(error) => return Failure::from_rustls(error, &self.peer_name),
            }
        }
        Failure::default()
    }

    /// Moves the plaintext rustls holds to `self.plaintext`.
    fn take_plaintext(&mut self) {
        let mut reader = self.tls.reader();
        // An error means there is none (WouldBlock); `read_plaintext` reports any other.
        while let Ok(chunk) = reader.fill_buf() {
            if chunk.is_empty() {
                break;
            }
            self.plaintext.extend(chunk);
            let taken = chunk.len();
            reader.consume(taken);
        }
    }
}

// One plus the ordinal in ETlsError.Interface.inc. Truncated (11) is detected by Pascal.
#[repr(i32)]
enum ErrorReason {
    HandshakeFailed = 1,
    CertificateExpired,
    CertificateNotYetValid,
    UnknownIssuer,
    NameMismatch,
    Blocked,
    Excluded,
    Revoked,
    BadCertificate,
    ProtocolError,
    EmptyStore = 12,
    Other,
}

impl Failure {
    fn new(reason: ErrorReason, detail: impl Into<String>) -> Self {
        Self { reason: reason as i32, detail: detail.into(), fingerprint: String::new() }
    }

    fn from_rustls(error: Error, server_name: &str) -> Self {
        match error {
            Error::AlertReceived(alert) => {
                let name = alert.as_str().map_or_else(|| format!("{alert:?}"), str::to_owned);
                let mut snake = String::new();
                for ch in name.chars() {
                    if ch.is_ascii_uppercase() && !snake.is_empty() {
                        snake.push('_');
                    }
                    snake.push(ch.to_ascii_lowercase());
                }
                Self::new(ErrorReason::HandshakeFailed, format!("the peer sent the alert {snake}"))
            }
            Error::InvalidCertificate(CertificateError::Other(ref other)) => {
                if let Some(error) = other.0.downcast_ref::<VerificationError>() {
                    return Self::from_verification(&error.0, server_name);
                }
                Self::new(ErrorReason::BadCertificate, format!("the certificate is invalid: {error}"))
            }
            Error::InvalidCertificate(reason) => {
                use CertificateError::*;
                let mapped = match reason {
                    Expired | ExpiredContext { .. } => TlsFailure::CertificateExpired,
                    NotValidYet | NotValidYetContext { .. } => TlsFailure::CertificateNotYetValid,
                    UnknownIssuer => TlsFailure::UnknownIssuer,
                    NotValidForName | NotValidForNameContext { .. } => TlsFailure::NameMismatch,
                    Revoked => TlsFailure::Revoked,
                    _ => TlsFailure::BadCertificate,
                };
                Self::from_verification(&TlsVerifyError {
                    reason: mapped,
                    certificate: None,
                    message: reason.to_string(),
                }, server_name)
            }
            Error::General(_) | Error::FailedToGetRandomBytes | Error::FailedToGetCurrentTime => {
                Self::new(ErrorReason::Other, error.to_string())
            }
            _ => Self::new(ErrorReason::ProtocolError, error.to_string()),
        }
    }

    fn from_verification(error: &TlsVerifyError, server_name: &str) -> Self {
        match error.reason {
            TlsFailure::CertificateExpired => Self::new(ErrorReason::CertificateExpired, "the certificate has expired"),
            TlsFailure::CertificateNotYetValid => Self::new(ErrorReason::CertificateNotYetValid, "the certificate is not valid yet"),
            TlsFailure::UnknownIssuer => Self::new(ErrorReason::UnknownIssuer, "the certificate was issued by an unknown authority"),
            TlsFailure::NameMismatch => Self::new(ErrorReason::NameMismatch, format!("the certificate is not valid for {server_name}")),
            TlsFailure::Blocked | TlsFailure::Excluded => {
                let fingerprint = error.certificate.map_or_else(String::new, |digest| {
                    digest.iter().map(|b| format!("{b:02x}")).collect()
                });
                let (reason, detail) = if error.reason == TlsFailure::Blocked {
                    (ErrorReason::Blocked, "blocked")
                } else {
                    (ErrorReason::Excluded, "excluded by the trust settings")
                };
                Self { reason: reason as i32, detail: format!("the certificate {fingerprint} is {detail}"), fingerprint }
            }
            TlsFailure::Revoked => Self::new(ErrorReason::Revoked, "the certificate has been revoked"),
            TlsFailure::BadCertificate => Self::new(ErrorReason::BadCertificate, format!("the certificate is invalid: {}", error.message)),
            TlsFailure::EmptyStore => Self::new(ErrorReason::EmptyStore, "the OS certificate store is empty"),
            TlsFailure::Other => Self::new(ErrorReason::Other, error.message.clone()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct ConfigHost(Mutex<Arc<TlsTrustSettings>>);

    impl TlsHost for ConfigHost {
        fn default_trust(&self) -> Arc<TlsTrustSettings> {
            self.0.lock().unwrap().clone()
        }

        fn set_default_trust(&self, trust: TlsTrustSettings) {
            *self.0.lock().unwrap() = Arc::new(trust);
        }

        fn verify_server(&self, _: &ServerVerification<'_>) -> Result<(), TlsVerifyError> {
            unreachable!("building a TLS config does not verify peers")
        }

        fn verify_client(&self, _: &ClientVerification<'_>) -> Result<(), TlsVerifyError> {
            unreachable!("building a TLS config does not verify peers")
        }

        fn trust_info(&self) -> puy_ext::TlsTrustInfo {
            unreachable!("building a TLS config only needs the default settings")
        }
    }

    fn test_server_options() -> ServerOptions {
        let identity = rcgen::generate_simple_self_signed(vec!["localhost".into()]).unwrap();
        ServerOptions {
            certificate_pem: identity.cert.pem(),
            private_key_pem: identity.signing_key.serialize_pem(),
            alpn: Vec::new(),
            tls13_only: false,
            client_auth: ClientAuth::Required,
            trust: Some(Arc::new(TlsTrustSettings {
                added: vec![identity.cert.der().to_vec()],
                ..TlsTrustSettings::default()
            })),
        }
    }

    // Equal settings reuse one session store. Changing any input makes a new config.
    #[test]
    fn reuses_server_config_for_equal_options() {
        let host: Arc<dyn TlsHost> = Arc::new(ConfigHost::default());
        let get = |options| server_config(options, Ok(Arc::clone(&host))).unwrap().config;
        let options = test_server_options();
        let first = get(options.clone());
        let mut same = options.clone();
        same.trust = Some(Arc::new(same.trust.as_deref().unwrap().clone()));
        assert!(Arc::ptr_eq(&first, &get(same)));

        let mut different_key = options.clone();
        different_key.private_key_pem.insert(0, '\n');
        assert!(!Arc::ptr_eq(&first, &get(different_key)));

        let mut different_trust = options.clone();
        Arc::make_mut(different_trust.trust.as_mut().unwrap()).excluded_certificates.push([1; 32]);
        assert!(!Arc::ptr_eq(&first, &get(different_trust)));

        host.set_default_trust(TlsTrustSettings::default());
        assert!(!Arc::ptr_eq(&first, &get(options)));
    }

    // Touching a config keeps it in the cache when the least recently used entry is evicted.
    #[test]
    fn evicts_oldest_server_config() {
        let host: Arc<dyn TlsHost> = Arc::new(ConfigHost::default());
        let mut options = test_server_options();
        let mut get = |name| {
            options.alpn = vec![format!("puy/{name}")];
            server_config(options.clone(), Ok(Arc::clone(&host))).unwrap().config
        };
        let first = get(0);
        let second = get(1);
        for i in 2..SERVER_CONFIG_CACHE_SIZE {
            get(i);
        }
        assert!(Arc::ptr_eq(&first, &get(0)));
        get(SERVER_CONFIG_CACHE_SIZE);
        assert!(Arc::ptr_eq(&first, &get(0)));
        assert!(!Arc::ptr_eq(&second, &get(1)));
    }

    // A connection's trust reuses its layered settings until either layer changes, so the
    // host's anchors for them are reused too.
    #[test]
    fn reuses_layered_trust_until_a_layer_changes() {
        let process = Arc::new(TlsTrustSettings::default());
        let mut trust = Trust::default();
        trust.exclude(&"0".repeat(64), false).unwrap();
        let first = trust.layered(&process);
        assert!(Arc::ptr_eq(&first, &trust.layered(&process)));
        let replaced = Arc::new(TlsTrustSettings::default());
        let second = trust.layered(&replaced);
        assert!(!Arc::ptr_eq(&first, &second));
        trust.exclude(&"1".repeat(64), true).unwrap();
        let third = trust.layered(&replaced);
        assert!(!Arc::ptr_eq(&second, &third));
        assert_eq!(third.excluded_public_keys, vec![[0x11; 32]]);
    }

    /// A transport that never becomes ready or closes.
    struct Idle;

    impl HostPollSource for Idle {
        fn is_closed(&self) -> bool {
            false
        }

        fn poll_ready(&self, _: &mut Context<'_>, _: Readiness) -> Poll<Readiness> {
            Poll::Pending
        }
    }

    struct CountWake(std::sync::atomic::AtomicUsize);

    impl std::task::Wake for CountWake {
        fn wake(self: Arc<Self>) {
            self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        }
    }

    #[test]
    fn gated_poll_source_keeps_no_waker_after_a_wait() {
        // Waits that end by a deadline (each in a task of its own) must not pile up wakers on
        // the gate of a long-lived TLS stream; only a wait's poll_closed keeps one, until it ends.
        let gate = Rc::new(PollGate::default());
        let source = GatedPollSource { inner: Rc::new(Idle), gate: Rc::clone(&gate) };
        for idx in 0..3 {
            let counter = Arc::new(CountWake(Default::default()));
            let waker = Waker::from(Arc::clone(&counter));
            let mut cx = Context::from_waker(&waker);
            assert!(source.poll_ready(&mut cx, Readiness { read: true, write: false }).is_pending());
            assert_eq!(gate.wakers.borrow().len(), 0, "{idx}");
            assert!(source.poll_closed(&mut cx).is_pending());
            assert_eq!(gate.wakers.borrow().len(), 1, "{idx}");
            source.forget_closed(&waker);
            assert_eq!(gate.wakers.borrow().len(), 0, "{idx}");
        }
        let counter = Arc::new(CountWake(Default::default()));
        let waker = Waker::from(Arc::clone(&counter));
        assert!(source.poll_closed(&mut Context::from_waker(&waker)).is_pending());
        gate.close();
        assert_eq!(counter.0.load(std::sync::atomic::Ordering::SeqCst), 1);
        assert!(source.is_closed());
    }
}
