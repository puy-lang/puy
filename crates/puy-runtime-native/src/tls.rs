//! The native TLS trust store and peer verification (docs/design/net.md 12.3–12.5).

use std::cell::RefCell;
use std::collections::HashSet;
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock, PoisonError, Weak};
use std::time::Duration;

use puy_host::{
    ClientVerification, ServerVerification, TlsFailure, TlsHost, TlsTrustInfo, TlsTrustReplace, TlsTrustSettings,
    TlsVerifyError,
};
use puy_tls_roots::{blocklist, bundled_blocklist};
use ring::digest::{SHA256, digest};
use rustls_pki_types::{CertificateDer, ServerName, TrustAnchor, UnixTime};
#[cfg(any(windows, target_os = "macos"))]
use rustls_platform_verifier::Verifier;
use webpki::{
    ALL_VERIFICATION_ALGS, Cert, EndEntityCert, KeyUsage, VerifiedPath, anchor_from_trusted_cert,
    spki_for_anchor,
};

type Fingerprint = [u8; 32];

#[derive(Default)]
pub(crate) struct Blocklist {
    certificates: HashSet<Fingerprint>,
    public_keys: HashSet<Fingerprint>,
}

impl Blocklist {
    fn bundled() -> Self {
        let mut list = Self::default();
        list.certificates.extend(bundled_blocklist::CERTIFICATES);
        list.public_keys.extend(bundled_blocklist::PUBLIC_KEYS);
        list
    }

    fn extend(&mut self, list: &blocklist::Blocklist) {
        self.certificates.extend(&list.certificates);
        self.public_keys.extend(&list.public_keys);
    }
}

/// The environment variables of the TLS runtime settings (`docs/design/net.md` 12.5–12.7).
pub const REQUIRE_OS_STORE_VAR: &str = "PUY_TLS_REQUIRE_OS_STORE";
pub const BLOCKLIST_VAR: &str = "PUY_TLS_BLOCKLIST";
pub const TRUST_ADD_VAR: &str = "PUY_TLS_TRUST_ADD";
pub const TRUST_EXCLUDE_VAR: &str = "PUY_TLS_TRUST_EXCLUDE";
pub const TRUST_REPLACE_VAR: &str = "PUY_TLS_TRUST_REPLACE";

/// The TLS runtime settings, read before the runtime starts.
#[derive(Clone, Debug, Default)]
pub(crate) struct TlsSettings {
    require_os_store: bool,
    /// Added blocklists with the paths they were read from.
    blocklists: Vec<(String, blocklist::Blocklist)>,
    trust: TlsTrustSettings,
}

static SETTINGS: Mutex<Option<TlsSettings>> = Mutex::new(None);

impl TlsSettings {
    /// Reads the settings from the environment variables that `var` returns. A value that
    /// cannot be used is the message of F0006 (requirements §9.8).
    pub(crate) fn from_env(var: impl Fn(&str) -> Option<OsString>) -> Result<Self, String> {
        let invalid = crate::settings::invalid_setting;
        let mut settings = Self::default();
        if let Some(value) = var(REQUIRE_OS_STORE_VAR) {
            settings.require_os_store = require_os_store_from(&value)?;
        }
        for path in paths(var(BLOCKLIST_VAR)) {
            let text = read(&path).map_err(|e| invalid(BLOCKLIST_VAR, e))?;
            let list = blocklist::parse(&text)
                .map_err(|e| invalid(BLOCKLIST_VAR, format!("`{}` {e}", display(&path))))?;
            settings.blocklists.push((display(&path), list));
        }
        for path in paths(var(TRUST_ADD_VAR)) {
            settings.trust.added.extend(pem_file(&path).map_err(|e| invalid(TRUST_ADD_VAR, e))?);
        }
        if let Some(value) = var(TRUST_EXCLUDE_VAR) {
            for hash in excluded_from(&value)? {
                // Either a certificate or a public key: compare it with both.
                settings.trust.excluded_certificates.push(hash);
                settings.trust.excluded_public_keys.push(hash);
            }
        }
        if let Some(value) = var(TRUST_REPLACE_VAR).filter(|v| !v.is_empty()) {
            settings.trust.replace = Some(if value == "bundled" {
                TlsTrustReplace::Bundled
            } else {
                TlsTrustReplace::Certificates(
                    pem_file(Path::new(&value)).map_err(|e| invalid(TRUST_REPLACE_VAR, e))?,
                )
            });
        }
        Ok(settings)
    }

    /// `PUY_TLS_REQUIRE_OS_STORE` asked for the OS's store.
    pub(crate) fn requires_os_store(&self) -> bool {
        self.require_os_store
    }

    /// Makes these the settings of the process's TLS host, which is created on first use.
    pub(crate) fn install(self) {
        *SETTINGS.lock().unwrap_or_else(PoisonError::into_inner) = Some(self);
    }
}

/// The value of `PUY_TLS_REQUIRE_OS_STORE` (F0006 when it is not one).
pub(crate) fn require_os_store_from(value: &OsStr) -> Result<bool, String> {
    match value.to_str() {
        Some("1" | "true") => Ok(true),
        Some("" | "0" | "false") => Ok(false),
        _ => Err(crate::settings::invalid_setting(
            REQUIRE_OS_STORE_VAR,
            format!("`{}` is not 0, 1, true or false", value.to_string_lossy()),
        )),
    }
}

/// The SHA-256 hashes of `PUY_TLS_TRUST_EXCLUDE`, separated by `,` (F0006 for one that is not).
pub(crate) fn excluded_from(value: &OsStr) -> Result<Vec<[u8; 32]>, String> {
    value
        .to_string_lossy()
        .split(',')
        .map(str::trim)
        .filter(|h| !h.is_empty())
        .map(|hash| {
            blocklist::parse_fingerprint(hash).ok_or_else(|| {
                crate::settings::invalid_setting(
                    TRUST_EXCLUDE_VAR,
                    format!("`{hash}` is not a SHA-256 in hex"),
                )
            })
        })
        .collect()
}

/// The paths of a path-list variable (`;` on Windows, `:` elsewhere), skipping empty ones.
fn paths(value: Option<OsString>) -> Vec<PathBuf> {
    value.map_or_else(Vec::new, |value| {
        std::env::split_paths(&value).filter(|path| !path.as_os_str().is_empty()).collect()
    })
}

/// A path as messages and the runtime information show it.
fn display(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

fn read(path: &Path) -> Result<String, String> {
    std::fs::read_to_string(path).map_err(|e| format!("cannot read `{}`: {e}", display(path)))
}

fn pem_file(path: &Path) -> Result<Vec<Vec<u8>>, String> {
    puy_tls_roots::pem::certificates(&read(path)?).map_err(|e| format!("`{}`: {e}", display(path)))
}

struct Root {
    anchor: TrustAnchor<'static>,
    certificate: Fingerprint,
    public_key: Fingerprint,
}

impl Root {
    fn from_der(der: &[u8]) -> Result<Self, webpki::Error> {
        let cert = CertificateDer::from(der);
        let anchor = anchor_from_trusted_cert(&cert)?.to_owned();
        Ok(Self::new(anchor, sha256(der)))
    }

    fn new(anchor: TrustAnchor<'static>, certificate: Fingerprint) -> Self {
        let public_key = sha256(spki_for_anchor(&anchor).as_ref());
        Self {
            anchor,
            certificate,
            public_key,
        }
    }
}

fn bundled_roots() -> &'static [Root] {
    static ROOTS: OnceLock<Vec<Root>> = OnceLock::new();
    ROOTS.get_or_init(|| {
        webpki_roots::TLS_SERVER_ROOTS
            .iter()
            .cloned()
            .zip(puy_tls_roots::CERTIFICATE_SHA256.iter().copied())
            .map(|(anchor, fingerprint)| Root::new(anchor, fingerprint))
            .collect()
    })
}

#[derive(Default)]
struct Roots {
    trusted: Vec<TrustAnchor<'static>>,
    rejected: Vec<(TrustAnchor<'static>, TlsVerifyError)>,
    #[cfg(any(windows, target_os = "macos"))]
    use_platform: bool,
    /// The OS verifier with the added certificates, made on first use.
    #[cfg(any(windows, target_os = "macos"))]
    platform: OnceLock<Verifier>,
}

impl Roots {
    fn add_der(&mut self, certificates: &[Vec<u8>], policy: &Policy<'_>) -> Result<(), TlsVerifyError> {
        for der in certificates {
            self.add(&Root::from_der(der).map_err(webpki_error)?, policy);
        }
        Ok(())
    }

    fn add(&mut self, root: &Root, policy: &Policy<'_>) {
        // TrustAnchor only contains the fields used to build a path. Check the full
        // certificate and the SPKI here, before it can be picked by the path builder.
        match policy.reject(root.certificate, Some(root.public_key)) {
            Some(err) => self.rejected.push((root.anchor.clone(), err)),
            None => self.trusted.push(root.anchor.clone()),
        }
    }
}

struct Policy<'a> {
    blocklist: &'a Blocklist,
    trust: &'a TlsTrustSettings,
}

impl Policy<'_> {
    fn has_certificates(&self) -> bool {
        !self.blocklist.certificates.is_empty() || !self.trust.excluded_certificates.is_empty()
    }

    fn has_public_keys(&self) -> bool {
        !self.blocklist.public_keys.is_empty() || !self.trust.excluded_public_keys.is_empty()
    }

    fn reject(
        &self,
        certificate: Fingerprint,
        public_key: Option<Fingerprint>,
    ) -> Option<TlsVerifyError> {
        if self.blocklist.certificates.contains(&certificate)
            || public_key.is_some_and(|key| self.blocklist.public_keys.contains(&key))
        {
            Some(TlsVerifyError {
                reason: TlsFailure::Blocked,
                certificate: Some(certificate),
                message: "the certificate is on the TLS blocklist".into(),
            })
        } else if self.trust.excluded_certificates.contains(&certificate)
            || public_key.is_some_and(|key| self.trust.excluded_public_keys.contains(&key))
        {
            Some(TlsVerifyError {
                reason: TlsFailure::Excluded,
                certificate: Some(certificate),
                message: "the certificate is excluded from TLS trust".into(),
            })
        } else {
            None
        }
    }

    fn check_cert(&self, cert: &Cert<'_>) -> Option<TlsVerifyError> {
        if !self.has_certificates() && !self.has_public_keys() {
            return None;
        }
        self.reject(
            sha256(cert.der().as_ref()),
            self.has_public_keys()
                .then(|| sha256(cert.subject_public_key_info().as_ref())),
        )
    }

    fn check_path(&self, path: &VerifiedPath<'_>) -> Option<TlsVerifyError> {
        self.check_cert(path.end_entity())
            .or_else(|| path.intermediate_certificates().find_map(|cert| self.check_cert(cert)))
    }
}

/// The trust anchors derived from one set of trust settings.
type CachedRoots = Arc<Result<Roots, TlsVerifyError>>;

#[derive(Clone, Copy, PartialEq, Eq)]
enum RootSource {
    ServerTrust,
    ClientTrust,
}

struct CachedTrust {
    source: RootSource,
    settings: Weak<TlsTrustSettings>,
    roots: CachedRoots,
}

/// How many sets of trust settings keep their anchors between handshakes.
const ROOTS_CACHE: usize = 8;

pub(crate) struct NativeTlsHost {
    os_roots: OnceLock<Vec<Root>>,
    blocklist: Blocklist,
    blocklist_files: Vec<String>,
    require_os_store: bool,
    /// The exclusions of the runtime settings, which `set_default_trust` keeps.
    runtime_exclusions: TlsTrustSettings,
    default_trust: Mutex<Arc<TlsTrustSettings>>,
    /// The anchors of recently used settings, newest last.
    roots: Mutex<Vec<CachedTrust>>,
    #[cfg(any(windows, target_os = "macos"))]
    default_platform: OnceLock<Verifier>,
    /// Roots the OS verifier also trusts: the simulated OS store of a test host. Empty for the
    /// process's host, whose OS verifier reads the real store.
    #[cfg(any(windows, target_os = "macos"))]
    platform_roots: Vec<Vec<u8>>,
}

pub(crate) fn process_host() -> Arc<dyn TlsHost> {
    static HOST: OnceLock<Arc<NativeTlsHost>> = OnceLock::new();
    HOST.get_or_init(|| {
        let settings = SETTINGS.lock().unwrap_or_else(PoisonError::into_inner).clone();
        // Acquiring the verifier during TTlsStream.Create must not read the OS store.
        Arc::new(NativeTlsHost::new(OnceLock::new(), settings.unwrap_or_default()))
    })
    .clone()
}

impl NativeTlsHost {
    fn new(os_roots: OnceLock<Vec<Root>>, settings: TlsSettings) -> Self {
        let mut blocklist = Blocklist::bundled();
        for (_, list) in &settings.blocklists {
            blocklist.extend(list);
        }
        let mut host = Self::with_blocklist(os_roots, blocklist, settings.require_os_store);
        host.blocklist_files = settings.blocklists.into_iter().map(|(path, _)| path).collect();
        host.runtime_exclusions = TlsTrustSettings {
            excluded_certificates: settings.trust.excluded_certificates.clone(),
            excluded_public_keys: settings.trust.excluded_public_keys.clone(),
            ..TlsTrustSettings::default()
        };
        host.default_trust = Mutex::new(Arc::new(settings.trust));
        host
    }

    fn with_blocklist(
        os_roots: OnceLock<Vec<Root>>,
        blocklist: Blocklist,
        require_os_store: bool,
    ) -> Self {
        Self {
            os_roots,
            blocklist,
            blocklist_files: Vec::new(),
            require_os_store,
            runtime_exclusions: TlsTrustSettings::default(),
            default_trust: Mutex::default(),
            roots: Mutex::default(),
            #[cfg(any(windows, target_os = "macos"))]
            default_platform: OnceLock::new(),
            #[cfg(any(windows, target_os = "macos"))]
            platform_roots: Vec::new(),
        }
    }

    fn store(os_roots: Vec<Vec<u8>>) -> OnceLock<Vec<Root>> {
        OnceLock::from(os_roots.iter().filter_map(|cert| Root::from_der(cert).ok()).collect::<Vec<_>>())
    }

    #[cfg(test)]
    fn with_store(
        os_roots: Vec<Vec<u8>>,
        blocklist: Blocklist,
        require_os_store: bool,
    ) -> Self {
        Self::with_blocklist(Self::store(os_roots), blocklist, require_os_store)
    }

    fn os_roots(&self) -> &[Root] {
        self.os_roots.get_or_init(|| {
            rustls_native_certs::load_native_certs()
                .certs
                .iter()
                .filter_map(|cert| Root::from_der(cert.as_ref()).ok())
                .collect()
        })
    }

    /// A host with a simulated OS store, the bundled blocklist and no runtime settings.
    pub(crate) fn test_host(os_roots: Vec<Vec<u8>>) -> Result<Arc<dyn TlsHost>, TlsVerifyError> {
        #[cfg(any(windows, target_os = "macos"))]
        let verifier = platform_verifier(&os_roots)?;

        #[cfg_attr(not(any(windows, target_os = "macos")), expect(unused_mut))]
        let mut host = Self::new(Self::store(os_roots.clone()), TlsSettings::default());
        #[cfg(any(windows, target_os = "macos"))]
        {
            host.default_platform.get_or_init(|| verifier);
            host.platform_roots = os_roots;
        }

        Ok(Arc::new(host))
    }

    /// Whether the default trust falls back to bundled roots.
    pub(crate) fn uses_bundled_roots(&self) -> bool {
        self.os_roots().is_empty() && !self.require_os_store
    }

    fn roots(&self, source: RootSource, policy: &Policy<'_>) -> Result<Roots, TlsVerifyError> {
        let mut roots = Roots::default();
        if source == RootSource::ClientTrust {
            let Some(TlsTrustReplace::Certificates(replacement)) = &policy.trust.replace else {
                return Err(verify_error(TlsFailure::Other, "TLS client trust requires explicit roots"));
            };
            roots.add_der(replacement, policy)?;
            return Ok(roots);
        }

        let certificates = match &policy.trust.replace {
            Some(TlsTrustReplace::Bundled) => bundled_roots(),
            Some(TlsTrustReplace::Certificates(replacement)) => {
                roots.add_der(replacement, policy)?;
                &[]
            }
            None if self.uses_bundled_roots() => bundled_roots(),
            None if self.os_roots().is_empty() => {
                return Err(verify_error(TlsFailure::EmptyStore, "the OS certificate store is empty"));
            }
            None => {
                #[cfg(any(windows, target_os = "macos"))]
                {
                    roots.use_platform = true;
                }
                self.os_roots()
            }
        };
        for root in certificates {
            roots.add(root, policy);
        }
        roots.add_der(&policy.trust.added, policy)?;
        Ok(roots)
    }

    /// The anchors for `trust`, reused while the same settings are in use. They are computed
    /// outside the lock, so handshakes with other settings do not wait for them.
    fn cached_roots(&self, trust: &Arc<TlsTrustSettings>, source: RootSource) -> CachedRoots {
        let find = |cache: &mut Vec<CachedTrust>| {
            cache.retain(|entry| entry.settings.strong_count() != 0);
            cache
                .iter()
                .find(|entry| entry.source == source && entry.settings.as_ptr() == Arc::as_ptr(trust))
                .map(|entry| Arc::clone(&entry.roots))
        };
        if let Some(roots) = find(&mut self.roots.lock().unwrap_or_else(PoisonError::into_inner)) {
            return roots;
        }
        let roots = Arc::new(self.roots(source, &Policy {
            blocklist: &self.blocklist,
            trust,
        }));
        let mut cache = self.roots.lock().unwrap_or_else(PoisonError::into_inner);
        // Another handshake may have computed the same anchors meanwhile.
        if let Some(existing) = find(&mut cache) {
            return existing;
        }
        if cache.len() == ROOTS_CACHE {
            cache.remove(0);
        }
        cache.push(CachedTrust {
            source,
            settings: Arc::downgrade(trust),
            roots: Arc::clone(&roots),
        });
        roots
    }

    #[cfg(any(windows, target_os = "macos"))]
    fn default_platform_verifier(&self) -> Result<&Verifier, TlsVerifyError> {
        if let Some(verifier) = self.default_platform.get() {
            return Ok(verifier);
        }
        let verifier = platform_verifier(&[])?;
        Ok(self.default_platform.get_or_init(|| verifier))
    }
}

struct Peer<'a> {
    end_entity: CertificateDer<'a>,
    intermediates: Vec<CertificateDer<'a>>,
    now: UnixTime,
}

impl<'a> Peer<'a> {
    fn new(end_entity: &'a [u8], intermediates: &[&'a [u8]], now_unix_secs: u64) -> Self {
        Self {
            end_entity: CertificateDer::from(end_entity),
            intermediates: intermediates.iter().copied().map(CertificateDer::from).collect(),
            now: UnixTime::since_unix_epoch(Duration::from_secs(now_unix_secs)),
        }
    }

    fn verify_path<'p>(
        &'p self,
        end_entity: &'p EndEntityCert<'p>,
        roots: &'p [TrustAnchor<'p>],
        policy: &Policy<'_>,
        server_name: Option<&ServerName<'_>>,
    ) -> Result<&'p TrustAnchor<'p>, TlsVerifyError>
    where
        'a: 'p,
    {
        let rejected = RefCell::new(None);
        let check_path = |path: &VerifiedPath<'_>| {
            if let Some(err) = policy.check_path(path) {
                rejected.borrow_mut().get_or_insert(err);
                return Err(webpki::Error::CertDistrusted);
            }
            Ok(())
        };
        let usage = if server_name.is_some() { KeyUsage::server_auth() } else { KeyUsage::client_auth() };
        let path = end_entity.verify_for_usage(
            ALL_VERIFICATION_ALGS,
            roots,
            &self.intermediates,
            self.now,
            usage,
            None,
            Some(&check_path),
        );
        let path = path.map_err(|err| {
            rejected.into_inner().unwrap_or_else(|| webpki_error(err))
        })?;
        if let Some(name) = server_name {
            end_entity.verify_is_valid_for_subject_name(name).map_err(webpki_error)?;
        }
        Ok(path.anchor())
    }

    fn verify_webpki(
        &self,
        roots: &Roots,
        policy: &Policy<'_>,
        server_name: Option<&ServerName<'_>>,
    ) -> Result<(), TlsVerifyError> {
        let end_entity = EndEntityCert::try_from(&self.end_entity).map_err(webpki_error)?;
        match self.verify_path(&end_entity, &roots.trusted, policy, server_name) {
            Err(err) if err.reason == TlsFailure::UnknownIssuer && !roots.rejected.is_empty() => {
                // A second search is diagnostic only. Report the removed anchor when it was
                // the only obstacle to an otherwise valid path.
                let all: Vec<_> = roots.trusted.iter().chain(roots.rejected.iter().map(|(a, _)| a))
                    .cloned().collect();
                if let Ok(anchor) = self.verify_path(&end_entity, &all, policy, server_name)
                    && let Some(index) = all.iter().position(|a| std::ptr::eq(a, anchor))
                    && let Some((_, rejection)) = index.checked_sub(roots.trusted.len())
                        .and_then(|i| roots.rejected.get(i))
                {
                    return Err(rejection.clone());
                }
                Err(err)
            }
            result => result.map(|_| ()),
        }
    }

    #[cfg(any(windows, target_os = "macos"))]
    fn verify_platform(
        &self,
        host: &NativeTlsHost,
        roots: &Roots,
        name: &ServerName<'_>,
        request: &ServerVerification<'_>,
    ) -> Result<(), TlsVerifyError> {
        use rustls::client::danger::ServerCertVerifier;

        let verifier = if request.trust.added.is_empty() {
            host.default_platform_verifier()?
        } else if let Some(verifier) = roots.platform.get() {
            verifier
        } else {
            // Kept with the anchors of these settings, so later handshakes reuse it.
            let added: Vec<_> =
                host.platform_roots.iter().chain(&request.trust.added).cloned().collect();
            let verifier = platform_verifier(&added)?;
            roots.platform.get_or_init(|| verifier)
        };
        verifier.verify_server_cert(
            &self.end_entity,
            &self.intermediates,
            name,
            request.ocsp_response,
            self.now,
        )
        .map(|_| ())
        .map_err(platform_error)
    }
}

impl TlsHost for NativeTlsHost {
    fn verify_server(&self, request: &ServerVerification<'_>) -> Result<(), TlsVerifyError> {
        let policy = Policy {
            blocklist: &self.blocklist,
            trust: request.trust,
        };
        let roots = self.cached_roots(request.trust, RootSource::ServerTrust);
        let roots = roots.as_ref().as_ref().map_err(Clone::clone)?;
        let name = ServerName::try_from(request.server_name)
            .map_err(|e| verify_error(TlsFailure::Other, e.to_string()))?;
        let peer = Peer::new(request.end_entity, request.intermediates, request.now_unix_secs);
        // The platform API does not expose its chain for blocklist and exclusion checks.
        peer.verify_webpki(roots, &policy, Some(&name))?;
        #[cfg(any(windows, target_os = "macos"))]
        if roots.use_platform {
            peer.verify_platform(self, roots, &name, request)?;
        }
        Ok(())
    }

    fn verify_client(&self, request: &ClientVerification<'_>) -> Result<(), TlsVerifyError> {
        let policy = Policy {
            blocklist: &self.blocklist,
            trust: request.trust,
        };
        let roots = self.cached_roots(request.trust, RootSource::ClientTrust);
        let roots = roots.as_ref().as_ref().map_err(Clone::clone)?;
        Peer::new(request.end_entity, request.intermediates, request.now_unix_secs)
            .verify_webpki(roots, &policy, None)
    }

    fn default_trust(&self) -> Arc<TlsTrustSettings> {
        Arc::clone(&self.default_trust.lock().unwrap_or_else(PoisonError::into_inner))
    }

    fn set_default_trust(&self, trust: TlsTrustSettings) {
        let trust = Arc::new(trust.layered(&self.runtime_exclusions));
        *self.default_trust.lock().unwrap_or_else(PoisonError::into_inner) = trust;
    }

    fn trust_info(&self) -> TlsTrustInfo {
        let trust = self.default_trust();
        TlsTrustInfo {
            bundled_roots: self.uses_bundled_roots(),
            blocklist_version: bundled_blocklist::VERSION.into(),
            blocklist_files: self.blocklist_files.clone(),
            added_fingerprints: trust.added.iter().map(|der| sha256(der)).collect(),
            trust,
        }
    }
}

fn verify_error(reason: TlsFailure, message: impl Into<String>) -> TlsVerifyError {
    TlsVerifyError {
        reason,
        certificate: None,
        message: message.into(),
    }
}

#[cfg(any(windows, target_os = "macos"))]
fn platform_verifier(added_roots: &[Vec<u8>]) -> Result<Verifier, TlsVerifyError> {
    let roots = added_roots.iter().cloned().map(CertificateDer::from);
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    Verifier::new_with_extra_roots(roots, provider).map_err(platform_error)
}

fn webpki_error(error: webpki::Error) -> TlsVerifyError {
    use webpki::Error::*;
    let reason = match error {
        CertExpired { .. } => TlsFailure::CertificateExpired,
        CertNotValidYet { .. } => TlsFailure::CertificateNotYetValid,
        UnknownIssuer => TlsFailure::UnknownIssuer,
        CertNotValidForName(_) | UnsupportedNameType => TlsFailure::NameMismatch,
        CertRevoked => TlsFailure::Revoked,
        BadDer | BadDerTime | CaUsedAsEndEntity | EndEntityUsedAsCa | ExtensionValueInvalid
        | InvalidCertValidity | InvalidSerialNumber | MalformedDnsIdentifier | MalformedExtensions
        | MalformedNameConstraint | EmptyEkuExtension | RequiredEkuNotFoundContext(_)
        | InvalidSignatureForPublicKey | SignatureAlgorithmMismatch | TrailingData(_)
        | UnsupportedCertVersion | UnsupportedCriticalExtension => TlsFailure::BadCertificate,
        _ => TlsFailure::Other,
    };
    verify_error(reason, error.to_string())
}

#[cfg(any(windows, target_os = "macos"))]
fn platform_error(error: rustls::Error) -> TlsVerifyError {
    use rustls::CertificateError::*;
    let reason = match &error {
        rustls::Error::InvalidCertificate(reason) => match reason {
            Expired | ExpiredContext { .. } => TlsFailure::CertificateExpired,
            NotValidYet | NotValidYetContext { .. } => TlsFailure::CertificateNotYetValid,
            UnknownIssuer => TlsFailure::UnknownIssuer,
            NotValidForName | NotValidForNameContext { .. } => TlsFailure::NameMismatch,
            Revoked => TlsFailure::Revoked,
            BadEncoding | BadSignature | InvalidPurpose | InvalidPurposeContext { .. }
            | UnhandledCriticalExtension => TlsFailure::BadCertificate,
            _ => TlsFailure::Other,
        },
        _ => TlsFailure::Other,
    };
    verify_error(reason, error.to_string())
}

fn sha256(bytes: &[u8]) -> Fingerprint {
    digest(&SHA256, bytes)
        .as_ref()
        .try_into()
        .expect("SHA-256 has a 32-byte digest")
}

#[cfg(test)]
mod tests {
    use std::time::{SystemTime, UNIX_EPOCH};

    use rcgen::{
        BasicConstraints, Certificate, CertificateParams, DnType, ExtendedKeyUsagePurpose, IsCa,
        Issuer, KeyPair, KeyUsagePurpose, PublicKeyData, date_time_ymd,
    };

    use super::*;

    fn now() -> u64 {
        SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs()
    }

    fn params(names: &[&str], start: u64, end: u64) -> CertificateParams {
        let mut params =
            CertificateParams::new(names.iter().map(|name| name.to_string()).collect::<Vec<_>>())
                .unwrap();
        let epoch = date_time_ymd(1970, 1, 1);
        params.not_before = epoch + Duration::from_secs(start);
        params.not_after = epoch + Duration::from_secs(end);
        params
    }

    const MONTH: u64 = 30 * 24 * 60 * 60;

    fn ca(name: &str, now: u64) -> CertificateParams {
        let mut params = params(&[], now - MONTH, now + MONTH);
        params.distinguished_name.push(DnType::CommonName, name);
        params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
        params.key_usages = vec![KeyUsagePurpose::KeyCertSign, KeyUsagePurpose::CrlSign];
        params
    }

    struct Chain {
        now: u64,
        root: Certificate,
        intermediate: Certificate,
        leaf: Certificate,
        leaf_key: KeyPair,
    }

    impl Chain {
        fn new(now: u64, start: u64, end: u64, name: &str, root_name: &str) -> Self {
            let root_key = KeyPair::generate().unwrap();
            let root_params = ca(root_name, now);
            let root = root_params.self_signed(&root_key).unwrap();
            let issuer = Issuer::new(root_params, &root_key);
            let intermediate_key = KeyPair::generate().unwrap();
            let intermediate_params = ca("Puy test intermediate", now);
            let intermediate = intermediate_params
                .signed_by(&intermediate_key, &issuer)
                .unwrap();
            let issuer = Issuer::new(intermediate_params, &intermediate_key);
            let leaf_key = KeyPair::generate().unwrap();
            let leaf = server(name, start, end).signed_by(&leaf_key, &issuer).unwrap();
            Self { now, root, intermediate, leaf, leaf_key }
        }

        fn localhost() -> Self {
            Self::localhost_with_root("Puy test root")
        }

        fn localhost_with_root(root_name: &str) -> Self {
            let now = now();
            Self::new(now, now - MONTH, now + MONTH, "localhost", root_name)
        }

        fn trust(&self) -> TlsTrustSettings {
            TlsTrustSettings {
                added: vec![self.root.der().to_vec()],
                ..TlsTrustSettings::default()
            }
        }

        fn verify(
            &self,
            host: &NativeTlsHost,
            name: &str,
            trust: &TlsTrustSettings,
        ) -> Result<(), TlsVerifyError> {
            let trust = Arc::new(trust.clone());
            host.verify_server(&ServerVerification {
                end_entity: self.leaf.der().as_ref(),
                intermediates: &[self.intermediate.der().as_ref()],
                server_name: name,
                ocsp_response: &[],
                now_unix_secs: self.now,
                trust: &trust,
            })
        }
    }

    fn server(name: &str, start: u64, end: u64) -> CertificateParams {
        let mut params = params(&[name], start, end);
        params.distinguished_name.push(DnType::CommonName, name);
        params.key_usages = vec![KeyUsagePurpose::DigitalSignature];
        params.extended_key_usages = vec![ExtendedKeyUsagePurpose::ServerAuth];
        params
    }

    fn empty_store() -> NativeTlsHost {
        NativeTlsHost::with_store(Vec::new(), Blocklist::default(), false)
    }

    fn fingerprint(bytes: &[u8]) -> Fingerprint {
        let mut expected = [0; 32];
        expected.copy_from_slice(ring::digest::digest(&ring::digest::SHA256, bytes).as_ref());
        expected
    }

    // A local CA can build a path through an intermediate to a TLS server.
    #[test]
    fn verifies_chain_through_added_root() {
        let chain = Chain::localhost();
        assert_eq!(chain.verify(&empty_store(), "localhost", &chain.trust()), Ok(()));
    }

    // An added root is trusted by the platform for the request that supplied it.
    #[cfg(any(windows, target_os = "macos"))]
    #[test]
    fn platform_verifies_chain_through_added_root() {
        let chain = Chain::localhost();
        let other = Chain::localhost_with_root("Puy unrelated root");
        let host = NativeTlsHost::with_store(
            vec![other.root.der().to_vec()],
            Blocklist::default(),
            false,
        );
        assert_eq!(chain.verify(&host, "localhost", &chain.trust()), Ok(()));
        assert!(host.default_platform.get().is_none());
    }

    // With no added roots, server verification uses the process's cached verifier.
    #[cfg(any(windows, target_os = "macos"))]
    #[test]
    fn reuses_default_platform_verifier() {
        let chain = Chain::localhost();
        let roots = vec![chain.root.der().to_vec()];
        let verifier = platform_verifier(&roots).unwrap();
        let host = NativeTlsHost::with_store(roots, Blocklist::default(), false);
        // Give the simulated OS store and its verifier the same root without installing
        // it in the machine's trust store. A fresh platform verifier would reject it.
        host.default_platform.set(verifier).unwrap();
        assert_eq!(chain.verify(&host, "localhost", &TlsTrustSettings::default()), Ok(()));
    }

    // An IP literal is matched against the iPAddress SAN.
    #[test]
    fn accepts_ip_address_names() {
        let now = now();
        let chain = Chain::new(now, now - MONTH, now + MONTH, "127.0.0.1", "Puy test root");
        let host = empty_store();
        assert_eq!(chain.verify(&host, "127.0.0.1", &chain.trust()), Ok(()));
        let error = chain.verify(&host, "127.0.0.2", &chain.trust()).unwrap_err();
        assert_eq!(error.reason, TlsFailure::NameMismatch);
    }

    // A valid chain for localhost does not authenticate a different DNS name.
    #[test]
    fn rejects_name_mismatch() {
        let chain = Chain::localhost();
        let error = chain.verify(&empty_store(), "other.test", &chain.trust()).unwrap_err();
        assert_eq!(error.reason, TlsFailure::NameMismatch);
    }

    // A malformed caller-supplied name has no certificate name to compare against.
    #[test]
    fn rejects_invalid_server_name() {
        let chain = Chain::localhost();
        let error = chain.verify(&empty_store(), "not a name", &chain.trust()).unwrap_err();
        assert_eq!(error.reason, TlsFailure::Other);
    }

    // An expired leaf reports the expiry even though the CA is still valid.
    #[test]
    fn rejects_expired_leaf() {
        let now = now();
        let chain = Chain::new(now, now - MONTH, now - 1, "localhost", "Puy test root");
        let error = chain.verify(&empty_store(), "localhost", &chain.trust()).unwrap_err();
        assert_eq!(error.reason, TlsFailure::CertificateExpired);
    }

    // The clock is checked against the leaf's start date.
    #[test]
    fn rejects_not_yet_valid_leaf() {
        let now = now();
        let chain = Chain::new(now, now + 1, now + MONTH, "localhost", "Puy test root");
        let error = chain.verify(&empty_store(), "localhost", &chain.trust()).unwrap_err();
        assert_eq!(error.reason, TlsFailure::CertificateNotYetValid);
    }

    // A presented intermediate without a trusted root cannot anchor the path.
    #[test]
    fn rejects_unknown_issuer() {
        let chain = Chain::localhost();
        let error = chain.verify(&empty_store(), "localhost", &TlsTrustSettings::default())
            .unwrap_err();
        assert_eq!(error.reason, TlsFailure::UnknownIssuer);
    }

    // A missing intermediate fails before the OS has a chance to fetch or cache it.
    #[test]
    fn rejects_missing_intermediate_before_platform_verification() {
        let chain = Chain::localhost();
        let host = NativeTlsHost::with_store(
            vec![chain.root.der().to_vec()],
            Blocklist::default(),
            false,
        );
        let error = host
            .verify_server(&ServerVerification {
                end_entity: chain.leaf.der().as_ref(),
                intermediates: &[],
                server_name: "localhost",
                ocsp_response: &[],
                now_unix_secs: chain.now,
                trust: &Arc::default(),
            })
            .unwrap_err();
        assert_eq!(error.reason, TlsFailure::UnknownIssuer);
        // The OS can also report UnknownIssuer. The cache shows whether it was consulted.
        #[cfg(any(windows, target_os = "macos"))]
        assert!(host.default_platform.get().is_none());
    }

    // An intermediate on the blocklist is identified by its certificate fingerprint.
    #[test]
    fn blocks_intermediate_by_certificate() {
        let chain = Chain::localhost();
        let hash = fingerprint(chain.intermediate.der().as_ref());
        let blocklist = Blocklist { certificates: HashSet::from([hash]), ..Default::default() };
        let host = NativeTlsHost::with_store(Vec::new(), blocklist, false);
        let error = chain.verify(&host, "localhost", &chain.trust()).unwrap_err();
        assert_eq!((error.reason, error.certificate), (TlsFailure::Blocked, Some(hash)));
    }

    // A public-key exclusion reports the certificate fingerprint of the rejected leaf.
    #[test]
    fn excludes_leaf_by_public_key() {
        let chain = Chain::localhost();
        let mut trust = chain.trust();
        trust.excluded_public_keys.push(fingerprint(&chain.leaf_key.subject_public_key_info()));
        let hash = fingerprint(chain.leaf.der().as_ref());
        let error = chain.verify(&empty_store(), "localhost", &trust).unwrap_err();
        assert_eq!((error.reason, error.certificate), (TlsFailure::Excluded, Some(hash)));
    }

    // The diagnostic search names a root removed from the set of trust anchors.
    #[test]
    fn reports_excluded_root() {
        let chain = Chain::localhost();
        let mut trust = chain.trust();
        let hash = fingerprint(chain.root.der().as_ref());
        trust.excluded_certificates.push(hash);
        let error = chain.verify(&empty_store(), "localhost", &trust).unwrap_err();
        assert_eq!((error.reason, error.certificate), (TlsFailure::Excluded, Some(hash)));
    }

    // Rejecting one path through a cross-signed intermediate leaves the other path usable.
    #[test]
    fn cross_signed_path_survives_block() {
        let now = now();
        let root_key = KeyPair::generate().unwrap();
        let alt_key = KeyPair::generate().unwrap();
        let root_params = ca("Puy test first root", now);
        let alt_params = ca("Puy test second root", now);
        let root = root_params.self_signed(&root_key).unwrap();
        let alt_root = alt_params.self_signed(&alt_key).unwrap();
        let intermediate_key = KeyPair::generate().unwrap();
        let intermediate_params = ca("Puy test cross-signed intermediate", now);
        let issuer = Issuer::new(root_params, &root_key);
        let alt_issuer = Issuer::new(alt_params, &alt_key);
        let intermediate = intermediate_params.signed_by(&intermediate_key, &issuer).unwrap();
        let alt_intermediate = intermediate_params.signed_by(&intermediate_key, &alt_issuer).unwrap();
        let issuer = Issuer::new(intermediate_params, &intermediate_key);
        let leaf = server("localhost", now - MONTH, now + MONTH)
            .signed_by(&KeyPair::generate().unwrap(), &issuer).unwrap();
        let hash = fingerprint(intermediate.der().as_ref());
        let blocklist = Blocklist { certificates: HashSet::from([hash]), ..Default::default() };
        let host = NativeTlsHost::with_store(Vec::new(), blocklist, false);

        assert_eq!(host.verify_server(&ServerVerification {
            end_entity: leaf.der().as_ref(),
            intermediates: &[intermediate.der().as_ref(), alt_intermediate.der().as_ref()],
            server_name: "localhost",
            ocsp_response: &[],
            now_unix_secs: now,
            trust: &Arc::new(TlsTrustSettings {
                added: vec![root.der().to_vec(), alt_root.der().to_vec()],
                ..Default::default()
            }),
        }), Ok(()));
    }

    // An empty OS store selects Mozilla trust anchors, which exclude the generated CA.
    #[test]
    fn falls_back_to_bundled_roots() {
        let chain = Chain::localhost();
        let host = empty_store();
        assert!(host.uses_bundled_roots());
        let error = chain.verify(&host, "localhost", &TlsTrustSettings::default()).unwrap_err();
        assert_eq!(error.reason, TlsFailure::UnknownIssuer);
    }

    // Requiring the OS store disables the fallback.
    #[test]
    fn fails_when_required_os_store_is_empty() {
        let chain = Chain::localhost();
        let host = NativeTlsHost::with_store(Vec::new(), Blocklist::default(), true);
        assert!(!host.uses_bundled_roots());
        assert_eq!(
            chain.verify(&host, "localhost", &TlsTrustSettings::default()),
            Err(TlsVerifyError {
                reason: TlsFailure::EmptyStore,
                certificate: None,
                message: "the OS certificate store is empty".into(),
            }),
        );
    }

    // Replacement starts from the supplied roots, then applies additions.
    #[test]
    fn replace_trusts_only_given_roots() {
        let original = Chain::localhost();
        let replacement = Chain::localhost_with_root("Puy replacement root");
        let added = Chain::localhost_with_root("Puy added root");
        let host = NativeTlsHost::with_store(
            vec![original.root.der().to_vec()], Blocklist::default(), false,
        );
        let trust = TlsTrustSettings {
            replace: Some(TlsTrustReplace::Certificates(vec![replacement.root.der().to_vec()])),
            added: vec![added.root.der().to_vec()],
            ..Default::default()
        };
        assert_eq!(replacement.verify(&host, "localhost", &trust), Ok(()));
        assert_eq!(added.verify(&host, "localhost", &trust), Ok(()));
        let error = original.verify(&host, "localhost", &trust).unwrap_err();
        assert_eq!(error.reason, TlsFailure::UnknownIssuer);
    }

    // Client authentication trusts only the explicit replacement, even with other usable roots.
    #[test]
    fn client_verification_uses_only_explicit_roots() {
        let now = now();
        let issue = |name| {
            let root_params = ca(name, now);
            let root_key = KeyPair::generate().unwrap();
            let root = root_params.self_signed(&root_key).unwrap();
            let issuer = Issuer::new(root_params, root_key);
            let mut client = params(&[], now - MONTH, now + MONTH);
            client.extended_key_usages = vec![ExtendedKeyUsagePurpose::ClientAuth];
            let client = client.signed_by(&KeyPair::generate().unwrap(), &issuer).unwrap();
            (root, client)
        };
        let (os_root, os_client) = issue("Puy OS store root");
        let (explicit_root, explicit_client) = issue("Puy client trust root");
        let host = NativeTlsHost::with_store(
            vec![os_root.der().to_vec()],
            Blocklist::default(),
            false,
        );
        let trust = Arc::new(TlsTrustSettings {
            replace: Some(TlsTrustReplace::Certificates(vec![explicit_root.der().to_vec()])),
            added: vec![os_root.der().to_vec()],
            ..TlsTrustSettings::default()
        });
        let verify = |client: &Certificate| {
            host.verify_client(&ClientVerification {
                end_entity: client.der().as_ref(),
                intermediates: &[],
                now_unix_secs: now,
                trust: &trust,
            })
        };
        assert_eq!(verify(&explicit_client), Ok(()));
        assert_eq!(verify(&os_client).unwrap_err().reason, TlsFailure::UnknownIssuer);
    }

    // An exclusion can select a bundled anchor using the full certificate fingerprint.
    #[test]
    fn excludes_bundled_root_by_certificate() {
        // DigiCert TLS ECC P384 Root G5 (Mozilla CCADB).
        let hash = [
            0x01, 0x8e, 0x13, 0xf0, 0x77, 0x25, 0x32, 0xcf, 0x80, 0x9b, 0xd1, 0xb1, 0x72, 0x81,
            0x86, 0x72, 0x83, 0xfc, 0x48, 0xc6, 0xe1, 0x3b, 0xe9, 0xc6, 0x98, 0x12, 0x85, 0x4a,
            0x49, 0x0c, 0x1b, 0x05,
        ];
        let host = empty_store();
        let roots = host.roots(RootSource::ServerTrust, &Policy {
            blocklist: &host.blocklist,
            trust: &TlsTrustSettings {
                replace: Some(TlsTrustReplace::Bundled),
                excluded_certificates: vec![hash],
                ..Default::default()
            },
        }).unwrap();
        assert_eq!(roots.rejected.len(), 1);
        assert_eq!(roots.rejected[0].1.reason, TlsFailure::Excluded);
        assert_eq!(roots.rejected[0].1.certificate, Some(hash));
        assert_eq!(roots.trusted.len() + 1, webpki_roots::TLS_SERVER_ROOTS.len());
    }

    /// A file in the temporary directory, removed when dropped.
    struct TempFile(std::path::PathBuf);

    impl TempFile {
        fn new(name: &str, contents: &str) -> Self {
            let path = std::env::temp_dir().join(format!("puy-tls-{}-{name}", std::process::id()));
            std::fs::write(&path, contents).unwrap();
            Self(path)
        }

        fn path(&self) -> OsString {
            self.0.clone().into_os_string()
        }
    }

    impl Drop for TempFile {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }

    fn settings(vars: &[(&str, OsString)]) -> Result<TlsSettings, String> {
        TlsSettings::from_env(|name| {
            vars.iter().find(|(var, _)| *var == name).map(|(_, value)| value.clone())
        })
    }

    fn hex(hash: &Fingerprint) -> String {
        hash.iter().map(|b| format!("{b:02x}")).collect()
    }

    // Each unusable runtime setting names its variable, so the CLI can report F0006.
    #[test]
    fn rejects_invalid_runtime_settings() {
        let missing = std::env::temp_dir().join("puy-tls-missing.pem").into_os_string();
        let bad_list = TempFile::new("bad.txt", "version 1\ncert 00\n");
        let no_certs = TempFile::new("empty.pem", "no certificates here\n");
        for (var, value, start) in [
            (REQUIRE_OS_STORE_VAR, OsString::from("yes"), "invalid runtime setting `PUY_TLS_REQUIRE_OS_STORE`: `yes` is not 0, 1, true or false"),
            (BLOCKLIST_VAR, missing.clone(), "invalid runtime setting `PUY_TLS_BLOCKLIST`: cannot read `"),
            (BLOCKLIST_VAR, bad_list.path(), "invalid runtime setting `PUY_TLS_BLOCKLIST`: `"),
            (TRUST_ADD_VAR, no_certs.path(), "invalid runtime setting `PUY_TLS_TRUST_ADD`: `"),
            (TRUST_EXCLUDE_VAR, OsString::from("abc"), "invalid runtime setting `PUY_TLS_TRUST_EXCLUDE`: `abc` is not a SHA-256 in hex"),
            (TRUST_REPLACE_VAR, missing.clone(), "invalid runtime setting `PUY_TLS_TRUST_REPLACE`: cannot read `"),
        ] {
            let error = settings(&[(var, value)]).unwrap_err();
            assert!(error.starts_with(start), "{var}: {error}");
        }
        let error = settings(&[(BLOCKLIST_VAR, bad_list.path())]).unwrap_err();
        assert!(error.ends_with("line 2: `00` is not a SHA-256 in hex"), "{error}");
        let error = settings(&[(TRUST_ADD_VAR, no_certs.path())]).unwrap_err();
        assert!(error.ends_with("the PEM text contains no certificates"), "{error}");
    }

    // The runtime settings add roots, exclusions and blocklists to the process's host.
    #[test]
    fn runtime_settings_configure_host() {
        let chain = Chain::localhost();
        let blocked = Chain::localhost();
        let roots = TempFile::new("roots.pem", &format!("{}{}", chain.root.pem(), blocked.root.pem()));
        let intermediate = hex(&fingerprint(blocked.intermediate.der().as_ref()));
        let list = TempFile::new("list.txt", &format!("version test\ncert {intermediate}\n"));
        let settings = settings(&[
            (REQUIRE_OS_STORE_VAR, OsString::from("1")),
            (BLOCKLIST_VAR, list.path()),
            (TRUST_ADD_VAR, roots.path()),
            (TRUST_REPLACE_VAR, OsString::from("bundled")),
        ])
        .unwrap();
        let host = NativeTlsHost::new(NativeTlsHost::store(Vec::new()), settings);
        let none = TlsTrustSettings::default();
        let verify = |chain: &Chain| {
            let trust = host.default_trust();
            host.verify_server(&ServerVerification {
                end_entity: chain.leaf.der().as_ref(),
                intermediates: &[chain.intermediate.der().as_ref()],
                server_name: "localhost",
                ocsp_response: &[],
                now_unix_secs: chain.now,
                trust: &trust,
            })
        };
        assert_eq!(verify(&chain), Ok(()));
        assert_eq!(verify(&blocked).unwrap_err().reason, TlsFailure::Blocked);
        let info = host.trust_info();
        assert_eq!(info.blocklist_files, vec![list.path().to_string_lossy().into_owned()]);
        assert!(!info.bundled_roots);
        assert_eq!(info.trust.replace, Some(TlsTrustReplace::Bundled));
        assert_eq!(info.trust.added.len(), 2);
        assert_ne!(*info.trust, none);
    }

    // SetDefault replaces the process trust, except the exclusions of the runtime settings.
    #[test]
    fn set_default_keeps_runtime_exclusions() {
        let chain = Chain::localhost();
        let leaf = fingerprint(chain.leaf.der().as_ref());
        let settings = settings(&[(TRUST_EXCLUDE_VAR, OsString::from(hex(&leaf).to_uppercase()))]).unwrap();
        let host = NativeTlsHost::new(NativeTlsHost::store(Vec::new()), settings);
        let before = host.default_trust();
        assert_eq!(before.excluded_certificates, vec![leaf]);
        assert_eq!(before.excluded_public_keys, vec![leaf]);
        host.set_default_trust(chain.trust());
        let after = host.default_trust();
        assert!(!Arc::ptr_eq(&before, &after));
        assert_eq!(after.added, chain.trust().added);
        assert_eq!(after.excluded_certificates, vec![leaf]);
        let error = chain.verify(&host, "localhost", &after).unwrap_err();
        assert_eq!((error.reason, error.certificate), (TlsFailure::Excluded, Some(leaf)));
    }

    // A connection's replacement drops the process's additions but keeps its exclusions.
    #[test]
    fn connection_replacement_layers_on_process_trust() {
        let process = Chain::localhost();
        let connection = Chain::localhost_with_root("Puy connection root");
        let excluded = fingerprint(connection.leaf.der().as_ref());
        let mut base = process.trust();
        base.excluded_certificates.push([7; 32]);
        let layered = base.layered(&TlsTrustSettings {
            replace: Some(TlsTrustReplace::Certificates(vec![connection.root.der().to_vec()])),
            excluded_certificates: vec![excluded],
            ..Default::default()
        });
        assert_eq!(layered.excluded_certificates, vec![[7; 32], excluded]);
        let host = empty_store();
        assert_eq!(process.verify(&host, "localhost", &layered).unwrap_err().reason, TlsFailure::UnknownIssuer);
        assert_eq!(connection.verify(&host, "localhost", &layered).unwrap_err().reason, TlsFailure::Excluded);
        let added = base.layered(&connection.trust());
        assert_eq!(process.verify(&host, "localhost", &added), Ok(()));
        assert_eq!(connection.verify(&host, "localhost", &added), Ok(()));
    }

    // The bundled blocklist applies to hosts built from the runtime settings.
    #[test]
    fn process_host_includes_bundled_blocklist() {
        let host = NativeTlsHost::new(NativeTlsHost::store(Vec::new()), TlsSettings::default());
        assert_eq!(host.blocklist.certificates.len(), bundled_blocklist::CERTIFICATES.len());
        assert_eq!(host.trust_info().blocklist_version, bundled_blocklist::VERSION);
    }

    // Handshakes with the same settings share the anchors; other settings get their own.
    #[test]
    fn caches_roots_per_settings() {
        let host = empty_store();
        let trust = Arc::new(TlsTrustSettings::default());
        let first = host.cached_roots(&trust, RootSource::ServerTrust);
        assert!(Arc::ptr_eq(&first, &host.cached_roots(&trust, RootSource::ServerTrust)));
        let other = Arc::new(TlsTrustSettings::default());
        assert!(!Arc::ptr_eq(&first, &host.cached_roots(&other, RootSource::ServerTrust)));
    }
}
