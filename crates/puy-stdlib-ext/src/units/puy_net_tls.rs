//! The TLS state machine for Puy.Net.Tls. Only the Pascal stream performs transport I/O.

#[cfg(feature = "tls")]
#[path = "../puy_net_tls/enabled.rs"]
mod enabled;

#[puy_ext::pascal_module(unit = "Puy.Net.Tls.Native")]
pub mod native {
    use std::future::Future;

    use puy_ext::prelude::*;

    #[pascal_class(name = "TPollSource", unit = "Puy.IO.Native")]
    pub type PollSource = crate::puy_io::native::PollSource;

    #[pascal_record(name = "TNativeTlsFailure")]
    #[derive(Default)]
    pub struct Failure {
        // Zero means success, otherwise one plus the ordinal of TTlsErrorReason.
        pub reason: i32,
        pub fingerprint: String,
        pub detail: String,
    }

    /// The settings of one `TTlsTrust` (`docs/design/net.md` 12.7).
    #[pascal_class(name = "TTlsTrustData")]
    pub struct TrustData {
        #[cfg(feature = "tls")]
        pub(super) inner: enabled::Trust,
    }

    // Keep identical Pascal signatures (and thus the same extension fingerprint) on all targets.
    #[pascal_methods]
    #[cfg_attr(not(feature = "tls"), allow(unused_variables))]
    impl TrustData {
        #[pascal_constructor]
        pub fn create() -> Result<Self, PasError> {
            #[cfg(feature = "tls")]
            return Ok(Self {
                inner: enabled::Trust::default(),
            });
            #[cfg(not(feature = "tls"))]
            unavailable()
        }

        /// The process-wide settings (`TTlsTrust.Default`).
        #[pascal_function]
        pub fn load_default(ctx: &mut CallCtx<'_>) -> Result<Self, PasError> {
            #[cfg(feature = "tls")]
            return Ok(Self {
                inner: enabled::Trust::load_default(ctx)?,
            });
            #[cfg(not(feature = "tls"))]
            unavailable()
        }

        #[pascal_function]
        pub fn store_default(&self, ctx: &mut CallCtx<'_>) -> Result<(), PasError> {
            #[cfg(feature = "tls")]
            return self.inner.store_default(ctx);
            #[cfg(not(feature = "tls"))]
            unavailable()
        }

        #[pascal_function]
        pub fn add_certificates(&mut self, pem: &str) -> Result<(), PasError> {
            #[cfg(feature = "tls")]
            return self.inner.add_certificates(pem);
            #[cfg(not(feature = "tls"))]
            unavailable()
        }

        #[pascal_function]
        pub fn exclude_certificate(&mut self, sha256: &str) -> Result<(), PasError> {
            #[cfg(feature = "tls")]
            return self.inner.exclude(sha256, false);
            #[cfg(not(feature = "tls"))]
            unavailable()
        }

        #[pascal_function]
        pub fn exclude_public_key(&mut self, sha256: &str) -> Result<(), PasError> {
            #[cfg(feature = "tls")]
            return self.inner.exclude(sha256, true);
            #[cfg(not(feature = "tls"))]
            unavailable()
        }

        #[pascal_function]
        pub fn replace_with(&mut self, pem: &str) -> Result<(), PasError> {
            #[cfg(feature = "tls")]
            return self.inner.replace_with(pem);
            #[cfg(not(feature = "tls"))]
            unavailable()
        }

        #[pascal_function]
        pub fn replace_with_bundled(&mut self) -> Result<(), PasError> {
            #[cfg(feature = "tls")]
            return self.inner.replace_with_bundled();
            #[cfg(not(feature = "tls"))]
            unavailable()
        }
    }

    #[pascal_class(name = "TTlsSession")]
    pub struct Session {
        #[cfg(feature = "tls")]
        inner: enabled::Session,
    }

    #[cfg(feature = "tls")]
    use super::enabled;

    #[cfg(not(feature = "tls"))]
    fn unavailable<T>() -> Result<T, PasError> {
        Err(PasError::new(
            "ENotSupportedException",
            "TLS is not available on this platform",
        ))
    }

    // Keep identical Pascal signatures (and thus the same extension fingerprint) on all targets.
    #[pascal_methods]
    #[cfg_attr(not(feature = "tls"), allow(unused_variables))]
    impl Session {
        #[pascal_constructor]
        #[allow(clippy::too_many_arguments)]
        pub fn create(
            ctx: &mut CallCtx<'_>,
            server_name: &str,
            alpn: Vec<String>,
            tls13_only: bool,
            accept_any: bool,
            trust: Option<PasObj<TrustData>>,
            certificate_pem: &str,
            private_key_pem: &str,
        ) -> Result<Self, PasError> {
            #[cfg(feature = "tls")]
            return Ok(Self {
                inner: enabled::Session::new_client(ctx, enabled::ClientOptions {
                    server_name, alpn, tls13_only, accept_any, trust, certificate_pem, private_key_pem,
                })?,
            });
            #[cfg(not(feature = "tls"))]
            unavailable()
        }

        #[pascal_constructor]
        pub fn create_server(
            ctx: &mut CallCtx<'_>,
            certificate_pem: String,
            private_key_pem: String,
            alpn: Vec<String>,
            tls13_only: bool,
            client_auth: i32,
            trust: Option<PasObj<TrustData>>,
        ) -> Result<Self, PasError> {
            #[cfg(feature = "tls")]
            return Ok(Self {
                inner: enabled::Session::new_server(
                    ctx, certificate_pem, private_key_pem, alpn, tls13_only, client_auth, trust,
                )?,
            });
            #[cfg(not(feature = "tls"))]
            unavailable()
        }

        #[pascal_function(cancel = "detach")]
        pub fn receive(
            &mut self,
            ctx: &mut CallCtx<'_>,
            bytes: &[u8],
            count: i32,
        ) -> impl Future<Output = Result<Failure, PasError>> + 'static {
            #[cfg(feature = "tls")]
            return self.inner.receive(ctx, bytes, count);
            #[cfg(not(feature = "tls"))]
            std::future::ready(unavailable())
        }

        #[pascal_function]
        pub fn outgoing(&mut self) -> Result<Vec<u8>, PasError> {
            #[cfg(feature = "tls")]
            return self.inner.outgoing();
            #[cfg(not(feature = "tls"))]
            unavailable()
        }

        #[pascal_function]
        pub fn read_plaintext(&mut self, count: i32) -> Result<Vec<u8>, PasError> {
            #[cfg(feature = "tls")]
            return self.inner.read_plaintext(count);
            #[cfg(not(feature = "tls"))]
            unavailable()
        }

        #[pascal_function]
        pub fn write_plaintext(
            &mut self,
            bytes: &[u8],
            offset: i32,
            count: i32,
        ) -> Result<i32, PasError> {
            #[cfg(feature = "tls")]
            return self.inner.write_plaintext(bytes, offset, count);
            #[cfg(not(feature = "tls"))]
            unavailable()
        }

        #[pascal_function]
        pub fn send_close_notify(&mut self) -> Result<(), PasError> {
            #[cfg(feature = "tls")]
            return self.inner.send_close_notify();
            #[cfg(not(feature = "tls"))]
            unavailable()
        }

        /// Whether the next read returns without reading the transport: decrypted plaintext is
        /// waiting, or the peer sent close_notify.
        #[pascal_function]
        pub fn has_pending_read(&self) -> Result<bool, PasError> {
            #[cfg(feature = "tls")]
            return self.inner.has_pending_read();
            #[cfg(not(feature = "tls"))]
            unavailable()
        }

        /// The poll source of the transport's `inner`, closed once the TLS stream closes
        /// (`docs/spec/stdlib/Puy.Net.Tls/README.md`).
        #[pascal_function]
        pub fn poll_source(&self, inner: PasObj<PollSource>) -> Result<PollSource, PasError> {
            #[cfg(feature = "tls")]
            return Ok(self.inner.poll_source(&*inner.borrow()?));
            #[cfg(not(feature = "tls"))]
            unavailable()
        }

        /// Marks the poll sources of this session closed and wakes the waits on them.
        #[pascal_function]
        pub fn close_poll(&self) -> Result<(), PasError> {
            #[cfg(feature = "tls")]
            return {
                self.inner.close_poll();
                Ok(())
            };
            #[cfg(not(feature = "tls"))]
            unavailable()
        }

        #[pascal_function]
        pub fn handshaking(&self) -> Result<bool, PasError> {
            #[cfg(feature = "tls")]
            return self.inner.handshaking();
            #[cfg(not(feature = "tls"))]
            unavailable()
        }

        #[pascal_function]
        pub fn peer_closed(&self) -> Result<bool, PasError> {
            #[cfg(feature = "tls")]
            return self.inner.peer_closed();
            #[cfg(not(feature = "tls"))]
            unavailable()
        }

        #[pascal_function]
        pub fn protocol_version(&self) -> Result<i32, PasError> {
            #[cfg(feature = "tls")]
            return self.inner.protocol_version();
            #[cfg(not(feature = "tls"))]
            unavailable()
        }

        #[pascal_function]
        pub fn cipher_suite(&self) -> Result<String, PasError> {
            #[cfg(feature = "tls")]
            return self.inner.cipher_suite();
            #[cfg(not(feature = "tls"))]
            unavailable()
        }

        #[pascal_function]
        pub fn negotiated_alpn(&self) -> Result<String, PasError> {
            #[cfg(feature = "tls")]
            return self.inner.negotiated_alpn();
            #[cfg(not(feature = "tls"))]
            unavailable()
        }

        #[pascal_function]
        pub fn peer_certificates(&self) -> Result<Vec<Vec<u8>>, PasError> {
            #[cfg(feature = "tls")]
            return self.inner.peer_certificates();
            #[cfg(not(feature = "tls"))]
            unavailable()
        }
    }

    #[cfg(all(test, not(feature = "tls")))]
    #[test]
    fn reports_tls_unavailable_without_feature() {
        // Wasm and Windows ARM64 bind the same routines, but cannot open a TLS session.
        let error = Session {}.outgoing().unwrap_err();
        assert!(matches!(error, PasError::Raise { class, message, .. }
            if class == "ENotSupportedException" && message == "TLS is not available on this platform"));
    }
}
