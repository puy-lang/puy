//! The Rust part of `Puy.Crypto`: the unit `Puy.Crypto.Native`, which the Pascal unit uses
//! (specification: `docs/spec/stdlib/Puy.Crypto/README.md`).
//!
//! The Pascal unit declares the types and checks the arguments; this unit computes. HMAC, HKDF,
//! PBKDF2 and the authenticated encryption come from `ring`, the comparison in constant time
//! from `subtle`, and random bytes from the isolate's source of random numbers on every call
//! (`CallCtx::random_fill`; no generator in user space; `docs/design/crypto.md` 3.1, 5.1). The
//! keys of an HMAC and of the authenticated encryption stay in Rust and cannot be read back from
//! Pascal (`docs/design/crypto.md` 3.3). The password hashes are Argon2 from `argon2`, computed on
//! the host's pool of threads (`CallCtx::offload`; `docs/design/crypto.md` 5.5). The signatures
//! are `ring`'s; the forms of their keys (PKCS#8, SPKI, PEM) are read and written in `keys.rs`.

#[path = "../puy_crypto/keys.rs"]
mod keys;
#[path = "../puy_crypto/password.rs"]
mod password;

#[puy_ext::pascal_module(unit = "Puy.Crypto.Native")]
pub mod native {
    use super::keys::{self, Kind};
    use super::password::{self, Costs};
    use puy_ext::prelude::*;
    use ring::signature::{self as sig, KeyPair as _};
    use ring::{aead, hkdf, hmac, pbkdf2, rand};
    use std::future::Future;
    use std::num::NonZeroU32;
    use subtle::ConstantTimeEq as _;

    /// The hash algorithms, by the ordinal of `THashAlgorithm` the Pascal unit passes.
    #[derive(Clone, Copy)]
    enum Algorithm {
        Sha256,
        Sha384,
        Sha512,
    }

    impl Algorithm {
        fn from_number(n: u8) -> Result<Algorithm, PasError> {
            Ok(match n {
                0 => Algorithm::Sha256,
                1 => Algorithm::Sha384,
                2 => Algorithm::Sha512,
                _ => return Err(PasError::argument("unknown hash algorithm")),
            })
        }

        fn hmac(self) -> hmac::Algorithm {
            match self {
                Algorithm::Sha256 => hmac::HMAC_SHA256,
                Algorithm::Sha384 => hmac::HMAC_SHA384,
                Algorithm::Sha512 => hmac::HMAC_SHA512,
            }
        }

        fn hkdf(self) -> hkdf::Algorithm {
            match self {
                Algorithm::Sha256 => hkdf::HKDF_SHA256,
                Algorithm::Sha384 => hkdf::HKDF_SHA384,
                Algorithm::Sha512 => hkdf::HKDF_SHA512,
            }
        }

        fn pbkdf2(self) -> pbkdf2::Algorithm {
            match self {
                Algorithm::Sha256 => pbkdf2::PBKDF2_HMAC_SHA256,
                Algorithm::Sha384 => pbkdf2::PBKDF2_HMAC_SHA384,
                Algorithm::Sha512 => pbkdf2::PBKDF2_HMAC_SHA512,
            }
        }
    }

    /// A count of bytes the Pascal unit has checked not to be negative.
    fn count(n: i32) -> Result<usize, PasError> {
        usize::try_from(n).map_err(|_| PasError::argument("the length must not be negative"))
    }

    /// `count` bytes of the host's source of random numbers. Without a source,
    /// `ENotSupportedException`; a failure of the source is a fatal error (F0001;
    /// requirements §8.9).
    #[pascal_function]
    pub fn random_bytes(ctx: &mut CallCtx<'_>, count: i32) -> Result<Vec<u8>, PasError> {
        let mut buf = vec![0; self::count(count)?];
        ctx.random_fill(&mut buf)?;
        Ok(buf)
    }

    /// 8 bytes of the host's source of random numbers, little-endian.
    #[pascal_function]
    pub fn random_uint64(ctx: &mut CallCtx<'_>) -> Result<u64, PasError> {
        let mut buf = [0; 8];
        ctx.random_fill(&mut buf)?;
        Ok(u64::from_le_bytes(buf))
    }

    /// A number from `min_value` up to but not including `max_value` (the Pascal unit checks
    /// `min_value < max_value`), every one equally likely: numbers from the source that would
    /// make the remainder favour the low values are drawn again.
    #[pascal_function]
    pub fn random_range(
        ctx: &mut CallCtx<'_>,
        min_value: i64,
        max_value: i64,
    ) -> Result<i64, PasError> {
        if min_value >= max_value {
            return Err(PasError::argument("the range is empty"));
        }
        // The width of the range, 1 to 2^64 - 1, in wrapping arithmetic
        let bound = max_value.wrapping_sub(min_value) as u64;
        // 2^64 mod bound: the numbers above u64::MAX - skew would make the remainder uneven
        let skew = (u64::MAX % bound + 1) % bound;
        loop {
            let x = random_uint64(ctx)?;
            if x <= u64::MAX - skew {
                return Ok(min_value.wrapping_add((x % bound) as i64));
            }
        }
    }

    /// An HMAC in progress (`THmac`). The context is taken out by `finish`.
    #[pascal_class(name = "THmacState")]
    pub struct HmacState {
        context: Option<hmac::Context>,
    }

    impl HmacState {
        fn context(&mut self) -> Result<&mut hmac::Context, PasError> {
            self.context
                .as_mut()
                .ok_or_else(|| PasError::invalid_operation("the HMAC was finished"))
        }
    }

    #[pascal_methods]
    impl HmacState {
        /// A new HMAC with `key` and the algorithm numbered `algorithm`.
        #[pascal_constructor]
        pub fn new(algorithm: u8, key: &[u8]) -> Result<Self, PasError> {
            let key = hmac::Key::new(Algorithm::from_number(algorithm)?.hmac(), key);
            Ok(Self {
                context: Some(hmac::Context::with_key(&key)),
            })
        }

        /// Adds bytes to the data.
        pub fn update(&mut self, data: &[u8]) -> Result<(), PasError> {
            self.context()?.update(data);
            Ok(())
        }

        /// Adds a string, as UTF-8, to the data.
        pub fn update_text(&mut self, data: &str) -> Result<(), PasError> {
            self.context()?.update(data.as_bytes());
            Ok(())
        }

        /// The HMAC of the data; the state cannot be used after it.
        pub fn finish(&mut self) -> Result<Vec<u8>, PasError> {
            let context = self
                .context
                .take()
                .ok_or_else(|| PasError::invalid_operation("the HMAC was finished"))?;
            Ok(context.sign().as_ref().to_vec())
        }
    }

    /// The HMAC of `data` with `key`.
    #[pascal_function]
    pub fn hmac_compute(algorithm: u8, key: &[u8], data: &[u8]) -> Result<Vec<u8>, PasError> {
        let key = hmac::Key::new(Algorithm::from_number(algorithm)?.hmac(), key);
        Ok(hmac::sign(&key, data).as_ref().to_vec())
    }

    /// Whether `tag` is the HMAC of `data` with `key`, compared in constant time.
    #[pascal_function]
    pub fn hmac_verify(
        algorithm: u8,
        key: &[u8],
        data: &[u8],
        tag: &[u8],
    ) -> Result<bool, PasError> {
        let key = hmac::Key::new(Algorithm::from_number(algorithm)?.hmac(), key);
        Ok(hmac::verify(&key, data, tag).is_ok())
    }

    /// A length of output for `hkdf::Prk::expand`.
    struct OutputLen(usize);

    impl hkdf::KeyType for OutputLen {
        fn len(&self) -> usize {
            self.0
        }
    }

    /// HKDF (RFC 5869): `length` bytes from `input_key` (the Pascal unit checks `length` against
    /// 255 times the size of the hash).
    #[pascal_function]
    pub fn derive_hkdf(
        algorithm: u8,
        salt: &[u8],
        input_key: &[u8],
        info: &[u8],
        length: i32,
    ) -> Result<Vec<u8>, PasError> {
        let mut out = vec![0; count(length)?];
        let prk = hkdf::Salt::new(Algorithm::from_number(algorithm)?.hkdf(), salt).extract(input_key);
        prk.expand(&[info], OutputLen(out.len()))
            .and_then(|okm| okm.fill(&mut out))
            .map_err(|_| PasError::argument("the length is too large for HKDF"))?;
        Ok(out)
    }

    /// PBKDF2 (RFC 8018) with HMAC: `length` bytes from `password` and `salt`.
    #[pascal_function]
    pub fn derive_pbkdf2(
        algorithm: u8,
        password: &[u8],
        salt: &[u8],
        iterations: i32,
        length: i32,
    ) -> Result<Vec<u8>, PasError> {
        let algorithm = Algorithm::from_number(algorithm)?.pbkdf2();
        let iterations = u32::try_from(iterations)
            .ok()
            .and_then(NonZeroU32::new)
            .ok_or_else(|| PasError::argument("the iterations must be positive"))?;
        let mut out = vec![0; count(length)?];
        pbkdf2::derive(algorithm, iterations, salt, password, &mut out);
        Ok(out)
    }

    /// PBKDF2 with a password given as a string, as UTF-8.
    #[pascal_function]
    pub fn derive_pbkdf2_text(
        algorithm: u8,
        password: &str,
        salt: &[u8],
        iterations: i32,
        length: i32,
    ) -> Result<Vec<u8>, PasError> {
        derive_pbkdf2(algorithm, password.as_bytes(), salt, iterations, length)
    }

    // The limits of the costs of a password hash, shared by the checks of `TArgon2Params` (in
    // Pascal) and the reading of PHC strings (`password::decode`), so that every hash `Hash` can
    // make is one `Verify` reads (`docs/spec/stdlib/Puy.Crypto/README.md` 10.2, 10.4).

    /// The largest memory cost, in KiB (1 GiB): a stored hash that was tampered with cannot make
    /// `Verify` take all the memory.
    #[pascal_const]
    pub const PASSWORD_MAX_MEMORY_KIB: u32 = 1048576;
    /// The least memory for each lane, in KiB (Argon2's own limit).
    #[pascal_const]
    pub const PASSWORD_MEMORY_PER_LANE_KIB: u32 = 8;
    /// The largest number of passes.
    #[pascal_const]
    pub const PASSWORD_MAX_ITERATIONS: u32 = 100;
    /// The largest number of lanes.
    #[pascal_const]
    pub const PASSWORD_MAX_PARALLELISM: u32 = 16;

    /// A cost or a length the Pascal unit has checked to be in range.
    fn positive(n: i32) -> Result<u32, PasError> {
        u32::try_from(n)
            .ok()
            .filter(|&n| n > 0)
            .ok_or_else(|| PasError::argument("the parameter must be positive"))
    }

    /// The reason the PHC string `encoded` is not a hash `TPasswordHash.Verify` reads, or an
    /// empty string when it is one (the Pascal unit raises `ECryptoError` with the reason).
    #[pascal_function]
    pub fn password_check(encoded: &str) -> String {
        password::decode(encoded).err().unwrap_or_default()
    }

    /// A new Argon2id hash of `password` (as UTF-8) with a random salt of `salt_length` bytes and
    /// the secret `secret`, as a PHC string. The salt is drawn here; the hash is computed on the
    /// host's pool of threads, or here without one.
    #[allow(clippy::too_many_arguments, reason = "the fields of TArgon2Params")]
    #[pascal_function(cancel = "detach")]
    pub fn password_hash(
        ctx: &mut CallCtx<'_>,
        password: &str,
        memory_kib: i32,
        iterations: i32,
        parallelism: i32,
        salt_length: i32,
        hash_length: i32,
        secret: &[u8],
    ) -> impl Future<Output = Result<String, PasError>> + 'static {
        let costs = (|| {
            Ok::<_, PasError>(Costs {
                memory_kib: positive(memory_kib)?,
                iterations: positive(iterations)?,
                parallelism: positive(parallelism)?,
                hash_length: positive(hash_length)? as usize,
            })
        })();
        let salt = count(salt_length).and_then(|n| {
            let mut salt = vec![0; n];
            ctx.random_fill(&mut salt)?;
            Ok(salt)
        });
        let work = match (costs, salt) {
            (Ok(costs), Ok(salt)) => {
                let password = password.as_bytes().to_vec();
                let secret = secret.to_vec();
                Ok(ctx.offload(move || {
                    password::compute(
                        argon2::Algorithm::Argon2id,
                        argon2::Version::V0x13,
                        costs,
                        &password,
                        &salt,
                        &secret,
                        &[],
                    )
                    .map(|hash| password::encode(costs, &salt, &hash))
                }))
            }
            (Err(e), _) | (_, Err(e)) => Err(e),
        };
        async move { work?.await?.map_err(PasError::argument) }
    }

    /// Whether `password` (as UTF-8) with the secret `secret` gives the hash the PHC string
    /// `encoded` holds (the Pascal unit has checked it with `password_check`). Computed as
    /// `password_hash` is, with the algorithm and parameters of the string.
    #[pascal_function(cancel = "detach")]
    pub fn password_verify(
        ctx: &mut CallCtx<'_>,
        password: &str,
        encoded: &str,
        secret: &[u8],
    ) -> impl Future<Output = Result<bool, PasError>> + 'static {
        let work = password::decode(encoded)
            .map_err(PasError::argument)
            .map(|encoded| {
                let password = password.as_bytes().to_vec();
                let secret = secret.to_vec();
                ctx.offload(move || password::verify(&encoded, &password, &secret))
            });
        async move { work?.await?.map_err(PasError::argument) }
    }

    /// Whether the hash the PHC string `encoded` holds differs from what `TPasswordHash.Hash`
    /// would make with the parameters given: not Argon2id of version 19, or another cost, salt
    /// length or hash length (the Pascal unit has checked `encoded` with `password_check`).
    #[pascal_function]
    pub fn password_needs_rehash(
        encoded: &str,
        memory_kib: i32,
        iterations: i32,
        parallelism: i32,
        salt_length: i32,
        hash_length: i32,
    ) -> Result<bool, PasError> {
        let e = password::decode(encoded).map_err(PasError::argument)?;
        Ok(e.algorithm != argon2::Algorithm::Argon2id
            || e.version != argon2::Version::V0x13
            || i64::from(e.memory_kib) != i64::from(memory_kib)
            || i64::from(e.iterations) != i64::from(iterations)
            || i64::from(e.parallelism) != i64::from(parallelism)
            || e.salt.len() as i64 != i64::from(salt_length)
            || e.hash.len() as i64 != i64::from(hash_length))
    }

    /// The algorithm of the authenticated encryption numbered `n` (the ordinal of
    /// `TAeadAlgorithm`).
    fn aead_algorithm(n: u8) -> Result<&'static aead::Algorithm, PasError> {
        Ok(match n {
            0 => &aead::AES_256_GCM,
            1 => &aead::CHACHA20_POLY1305,
            _ => return Err(PasError::argument("unknown AEAD algorithm")),
        })
    }

    /// The sealed form of `plain`: the nonce, the ciphertext and the tag, in this order
    /// (`docs/spec/stdlib/Puy.Crypto/README.md` 9). Only the tests give the nonce; `AeadKey::seal`
    /// draws it from the source of random numbers.
    pub(super) fn seal_with_nonce(
        key: &aead::LessSafeKey,
        nonce: [u8; aead::NONCE_LEN],
        plain: &[u8],
        associated_data: &[u8],
    ) -> Result<Vec<u8>, PasError> {
        let mut body = plain.to_vec();
        key.seal_in_place_append_tag(
            aead::Nonce::assume_unique_for_key(nonce),
            aead::Aad::from(associated_data),
            &mut body,
        )
        .map_err(|_| PasError::argument("the plaintext is too long"))?;
        let mut out = Vec::with_capacity(aead::NONCE_LEN + body.len());
        out.extend_from_slice(&nonce);
        out.extend_from_slice(&body);
        Ok(out)
    }

    /// The plaintext of the sealed form `sealed`, or `None` when it does not pass the check of
    /// its tag (also when it is too short to hold the nonce and the tag).
    pub(super) fn open_sealed(
        key: &aead::LessSafeKey,
        sealed: &[u8],
        associated_data: &[u8],
    ) -> Option<Vec<u8>> {
        let tag_len = key.algorithm().tag_len();
        if sealed.len() < aead::NONCE_LEN + tag_len {
            return None;
        }
        let (nonce, body) = sealed.split_at(aead::NONCE_LEN);
        let nonce = aead::Nonce::try_assume_unique_for_key(nonce).ok()?;
        let mut body = body.to_vec();
        let plain_len = key
            .open_in_place(nonce, aead::Aad::from(associated_data), &mut body)
            .ok()?
            .len();
        body.truncate(plain_len);
        Some(body)
    }

    /// A key of the authenticated encryption (`TAead`).
    #[pascal_class(name = "TAeadKey")]
    pub struct AeadKey {
        key: aead::LessSafeKey,
    }

    #[pascal_methods]
    impl AeadKey {
        /// A key of the algorithm numbered `algorithm` (the Pascal unit checks the length).
        #[pascal_constructor]
        pub fn new(algorithm: u8, key: &[u8]) -> Result<Self, PasError> {
            let key = aead::UnboundKey::new(aead_algorithm(algorithm)?, key)
                .map_err(|_| PasError::argument("the key has the wrong length"))?;
            Ok(Self {
                key: aead::LessSafeKey::new(key),
            })
        }

        /// The sealed form of `plain` under a nonce of 96 random bits.
        pub fn seal(
            &self,
            ctx: &mut CallCtx<'_>,
            plain: &[u8],
            associated_data: &[u8],
        ) -> Result<Vec<u8>, PasError> {
            let mut nonce = [0; aead::NONCE_LEN];
            ctx.random_fill(&mut nonce)?;
            seal_with_nonce(&self.key, nonce, plain, associated_data)
        }

        /// The plaintext of `sealed`, or no value when it does not pass the check of its tag.
        pub fn open(&self, sealed: &[u8], associated_data: &[u8]) -> Option<Vec<u8>> {
            open_sealed(&self.key, sealed, associated_data)
        }
    }

    /// The algorithms of the signatures, by the ordinal of `TSignatureAlgorithm`.
    #[derive(Clone, Copy)]
    enum SignatureAlgorithm {
        Ed25519,
        EcdsaP256Sha256,
        EcdsaP384Sha384,
        RsaPkcs1(&'static dyn sig::RsaEncoding, &'static sig::RsaParameters),
        RsaPss(&'static dyn sig::RsaEncoding, &'static sig::RsaParameters),
    }

    impl SignatureAlgorithm {
        fn from_number(n: u8) -> Result<SignatureAlgorithm, PasError> {
            use SignatureAlgorithm::*;
            Ok(match n {
                0 => Ed25519,
                1 => EcdsaP256Sha256,
                2 => EcdsaP384Sha384,
                3 => RsaPkcs1(&sig::RSA_PKCS1_SHA256, &sig::RSA_PKCS1_2048_8192_SHA256),
                4 => RsaPkcs1(&sig::RSA_PKCS1_SHA384, &sig::RSA_PKCS1_2048_8192_SHA384),
                5 => RsaPkcs1(&sig::RSA_PKCS1_SHA512, &sig::RSA_PKCS1_2048_8192_SHA512),
                6 => RsaPss(&sig::RSA_PSS_SHA256, &sig::RSA_PSS_2048_8192_SHA256),
                7 => RsaPss(&sig::RSA_PSS_SHA384, &sig::RSA_PSS_2048_8192_SHA384),
                8 => RsaPss(&sig::RSA_PSS_SHA512, &sig::RSA_PSS_2048_8192_SHA512),
                _ => return Err(PasError::argument("unknown signature algorithm")),
            })
        }

        fn kind(self) -> Kind {
            match self {
                SignatureAlgorithm::Ed25519 => Kind::Ed25519,
                SignatureAlgorithm::EcdsaP256Sha256 => Kind::P256,
                SignatureAlgorithm::EcdsaP384Sha384 => Kind::P384,
                SignatureAlgorithm::RsaPkcs1(..) | SignatureAlgorithm::RsaPss(..) => Kind::Rsa,
            }
        }

        fn ecdsa_signing(self) -> &'static sig::EcdsaSigningAlgorithm {
            match self {
                SignatureAlgorithm::EcdsaP384Sha384 => &sig::ECDSA_P384_SHA384_FIXED_SIGNING,
                _ => &sig::ECDSA_P256_SHA256_FIXED_SIGNING,
            }
        }

        fn verification(self) -> &'static dyn sig::VerificationAlgorithm {
            match self {
                SignatureAlgorithm::Ed25519 => &sig::ED25519,
                SignatureAlgorithm::EcdsaP256Sha256 => &sig::ECDSA_P256_SHA256_FIXED,
                SignatureAlgorithm::EcdsaP384Sha384 => &sig::ECDSA_P384_SHA384_FIXED,
                SignatureAlgorithm::RsaPkcs1(_, v) | SignatureAlgorithm::RsaPss(_, v) => v,
            }
        }

        /// Whether `ring` draws random numbers to sign with this algorithm: the nonces of ECDSA
        /// and the salt of PSS.
        fn signing_draws_random(self) -> bool {
            self.loading_draws_random() || matches!(self, SignatureAlgorithm::RsaPss(..))
        }

        /// Whether `ring` draws random numbers to load a private key of this algorithm: ECDSA
        /// keys, for the key `ring` mixes into the nonces.
        fn loading_draws_random(self) -> bool {
            matches!(
                self,
                SignatureAlgorithm::EcdsaP256Sha256 | SignatureAlgorithm::EcdsaP384Sha384
            )
        }
    }

    /// The error of `ring`'s own source of random numbers failing, as when there is none.
    fn ring_random_failed() -> PasError {
        puy_ext::HostError::unsupported(
            "the source of random numbers is not available on this target",
        )
        .into()
    }

    /// Runs `f` with `ring`'s own source of random numbers (the OS's). The browser
    /// (`wasm32-unknown-unknown`) has none, so there it fails as when the isolate has no source
    /// (`docs/spec/stdlib/Puy.Crypto/README.md` 11.5).
    fn with_ring_random<T>(
        f: impl FnOnce(&dyn rand::SecureRandom) -> Result<T, PasError>,
    ) -> Result<T, PasError> {
        #[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
        return f(&rand::SystemRandom::new());
        #[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
        {
            let _ = f;
            Err(ring_random_failed())
        }
    }

    /// Checks that the isolate has a source of random numbers before `ring` draws from its own
    /// (`ring` takes no other source; `docs/spec/stdlib/Puy.Crypto/README.md` 11.5), so that a
    /// host without one, or one that does not permit it, refuses as `TCryptoRandom` does.
    fn require_random(ctx: &mut CallCtx<'_>, draws: bool) -> Result<(), PasError> {
        if draws {
            ctx.random_fill(&mut [])?;
        }
        Ok(())
    }

    /// A private key of `ring`.
    enum Signer {
        Ed25519(sig::Ed25519KeyPair),
        Ecdsa(sig::EcdsaKeyPair),
        Rsa(sig::RsaKeyPair),
    }

    /// The reason `ring` rejected a key. The size of an RSA modulus is checked before `ring`
    /// sees the key (`keys::check_pkcs8`), so the reasons left are `ring`'s own, as it names
    /// them (`ring` shows them only as text: check the golden cases when upgrading it).
    fn rejected(e: ring::error::KeyRejected) -> String {
        format!("the key was rejected ({e})")
    }

    /// A private key of a signature (`TSigningKey`), or the reason it could not be read.
    #[pascal_class(name = "TSignerState")]
    pub struct SignerState {
        algorithm: u8,
        key: Result<(Signer, Vec<u8>), String>,
    }

    impl SignerState {
        /// The key of the PKCS#8 `pkcs8` for the algorithm numbered `algorithm`.
        fn load(
            ctx: &mut CallCtx<'_>,
            algorithm: u8,
            pkcs8: Result<Vec<u8>, String>,
        ) -> Result<SignerState, PasError> {
            let alg = SignatureAlgorithm::from_number(algorithm)?;
            let pkcs8 = pkcs8.and_then(|der| keys::check_pkcs8(&der, alg.kind()).map(|()| der));
            let key = match pkcs8 {
                Ok(der) => {
                    require_random(ctx, alg.loading_draws_random())?;
                    let signer = match alg {
                        SignatureAlgorithm::Ed25519 => {
                            sig::Ed25519KeyPair::from_pkcs8_maybe_unchecked(&der)
                                .map(Signer::Ed25519)
                        }
                        SignatureAlgorithm::EcdsaP256Sha256
                        | SignatureAlgorithm::EcdsaP384Sha384 => with_ring_random(|rng| {
                            Ok(sig::EcdsaKeyPair::from_pkcs8(alg.ecdsa_signing(), &der, rng)
                                .map(Signer::Ecdsa))
                        })?,
                        SignatureAlgorithm::RsaPkcs1(..) | SignatureAlgorithm::RsaPss(..) => {
                            sig::RsaKeyPair::from_pkcs8(&der).map(Signer::Rsa)
                        }
                    };
                    match signer {
                        Ok(signer) => Ok((signer, der)),
                        // `ring` tells a failure of its source only by this text; when upgrading
                        // `ring`, check that it is still the one of `KeyRejected::rng_failed`
                        Err(e) if e.to_string() == "RNG failed" => return Err(ring_random_failed()),
                        Err(e) => Err(rejected(e)),
                    }
                }
                Err(reason) => Err(reason),
            };
            Ok(SignerState { algorithm, key })
        }

        fn signer(&self) -> Result<&(Signer, Vec<u8>), PasError> {
            self.key
                .as_ref()
                .map_err(|_| PasError::invalid_operation("the key was not read"))
        }
    }

    #[pascal_methods]
    impl SignerState {
        /// The reason the key could not be read, or an empty string when it was.
        pub fn error(&self) -> String {
            self.key.as_ref().err().cloned().unwrap_or_default()
        }

        /// The signature of `message`.
        pub fn sign(&self, ctx: &mut CallCtx<'_>, message: &[u8]) -> Result<Vec<u8>, PasError> {
            let alg = SignatureAlgorithm::from_number(self.algorithm)?;
            let (signer, _) = self.signer()?;
            require_random(ctx, alg.signing_draws_random())?;
            match (signer, alg) {
                (Signer::Ed25519(key), _) => Ok(key.sign(message).as_ref().to_vec()),
                (Signer::Ecdsa(key), _) => with_ring_random(|rng| {
                    key.sign(rng, message)
                        .map(|s| s.as_ref().to_vec())
                        .map_err(|_| ring_random_failed())
                }),
                (
                    Signer::Rsa(key),
                    SignatureAlgorithm::RsaPkcs1(encoding, _)
                    | SignatureAlgorithm::RsaPss(encoding, _),
                ) => {
                    // `ring` takes a source for PKCS#1 v1.5 too, though it draws nothing
                    with_ring_random(|rng| {
                        let mut out = vec![0; key.public().modulus_len()];
                        key.sign(encoding, rng, message, &mut out)
                            .map_err(|_| ring_random_failed())?;
                        Ok(out)
                    })
                }
                (Signer::Rsa(_), _) => Err(PasError::invalid_operation(
                    "the RSA key has no RSA algorithm",
                )),
            }
        }

        /// The raw public key (the form `TVerifyingKey.FromRaw` reads).
        pub fn public_key(&self) -> Result<Vec<u8>, PasError> {
            Ok(match &self.signer()?.0 {
                Signer::Ed25519(key) => key.public_key().as_ref().to_vec(),
                Signer::Ecdsa(key) => key.public_key().as_ref().to_vec(),
                Signer::Rsa(key) => key.public_key().as_ref().to_vec(),
            })
        }

        /// The key in PKCS#8.
        pub fn export_pkcs8(&self) -> Result<Vec<u8>, PasError> {
            Ok(self.signer()?.1.clone())
        }

        /// The key in PEM (`PRIVATE KEY`).
        pub fn export_pem(&self) -> Result<String, PasError> {
            Ok(keys::to_pem(&self.signer()?.1, true))
        }
    }

    /// A new private key of the algorithm numbered `algorithm` (not RSA: the Pascal unit refuses
    /// it). An Ed25519 key is the seed of 32 bytes from the isolate's source; `ring` makes an
    /// ECDSA key from its own source.
    #[pascal_function]
    pub fn signer_generate(ctx: &mut CallCtx<'_>, algorithm: u8) -> Result<SignerState, PasError> {
        let alg = SignatureAlgorithm::from_number(algorithm)?;
        let pkcs8 = match alg {
            SignatureAlgorithm::Ed25519 => {
                let mut seed = [0; 32];
                ctx.random_fill(&mut seed)?;
                keys::ed25519_pkcs8(&seed)
            }
            SignatureAlgorithm::EcdsaP256Sha256 | SignatureAlgorithm::EcdsaP384Sha384 => {
                require_random(ctx, true)?;
                with_ring_random(|rng| {
                    sig::EcdsaKeyPair::generate_pkcs8(alg.ecdsa_signing(), rng)
                        .map(|doc| doc.as_ref().to_vec())
                        .map_err(|_| ring_random_failed())
                })?
            }
            SignatureAlgorithm::RsaPkcs1(..) | SignatureAlgorithm::RsaPss(..) => {
                return Err(PasError::argument("RSA keys cannot be generated"))
            }
        };
        SignerState::load(ctx, algorithm, Ok(pkcs8))
    }

    /// The private key of the PKCS#8 `der`.
    #[pascal_function]
    pub fn signer_from_pkcs8(
        ctx: &mut CallCtx<'_>,
        algorithm: u8,
        der: &[u8],
    ) -> Result<SignerState, PasError> {
        SignerState::load(ctx, algorithm, Ok(der.to_vec()))
    }

    /// The private key of the PEM `pem` (`PRIVATE KEY`, `RSA PRIVATE KEY` or `EC PRIVATE KEY`).
    #[pascal_function]
    pub fn signer_from_pem(
        ctx: &mut CallCtx<'_>,
        algorithm: u8,
        pem: &str,
    ) -> Result<SignerState, PasError> {
        let kind = SignatureAlgorithm::from_number(algorithm)?.kind();
        SignerState::load(ctx, algorithm, keys::private_from_pem(pem, kind))
    }

    /// A public key of a signature (`TVerifyingKey`) in its raw form, or the reason it could not
    /// be read.
    #[pascal_class(name = "TVerifierState")]
    pub struct VerifierState {
        algorithm: u8,
        key: Result<Vec<u8>, String>,
    }

    impl VerifierState {
        fn new(algorithm: u8, key: impl FnOnce(Kind) -> Result<Vec<u8>, String>) -> Result<Self, PasError> {
            let kind = SignatureAlgorithm::from_number(algorithm)?.kind();
            Ok(VerifierState {
                algorithm,
                key: key(kind),
            })
        }

        fn raw(&self) -> Result<(&[u8], Kind), PasError> {
            let kind = SignatureAlgorithm::from_number(self.algorithm)?.kind();
            self.key
                .as_deref()
                .map(|raw| (raw, kind))
                .map_err(|_| PasError::invalid_operation("the key was not read"))
        }
    }

    #[pascal_methods]
    impl VerifierState {
        /// The reason the key could not be read, or an empty string when it was.
        pub fn error(&self) -> String {
            self.key.as_ref().err().cloned().unwrap_or_default()
        }

        /// Whether `signature` is a signature of `message` with this key.
        pub fn verify(&self, message: &[u8], signature: &[u8]) -> Result<bool, PasError> {
            let alg = SignatureAlgorithm::from_number(self.algorithm)?;
            let (raw, _) = self.raw()?;
            Ok(sig::UnparsedPublicKey::new(alg.verification(), raw)
                .verify(message, signature)
                .is_ok())
        }

        /// The key in SPKI.
        pub fn export_spki(&self) -> Result<Vec<u8>, PasError> {
            let (raw, kind) = self.raw()?;
            Ok(keys::raw_to_spki(raw, kind))
        }

        /// The key in PEM (`PUBLIC KEY`).
        pub fn export_pem(&self) -> Result<String, PasError> {
            let (raw, kind) = self.raw()?;
            Ok(keys::to_pem(&keys::raw_to_spki(raw, kind), false))
        }
    }

    /// The public key of the SPKI `der`.
    #[pascal_function]
    pub fn verifier_from_spki(algorithm: u8, der: &[u8]) -> Result<VerifierState, PasError> {
        VerifierState::new(algorithm, |kind| keys::spki_to_raw(der, kind))
    }

    /// The public key of the PEM `pem` (`PUBLIC KEY` or `RSA PUBLIC KEY`).
    #[pascal_function]
    pub fn verifier_from_pem(algorithm: u8, pem: &str) -> Result<VerifierState, PasError> {
        VerifierState::new(algorithm, |kind| keys::public_from_pem(pem, kind))
    }

    /// The public key of its raw form `raw`.
    #[pascal_function]
    pub fn verifier_from_raw(algorithm: u8, raw: &[u8]) -> Result<VerifierState, PasError> {
        VerifierState::new(algorithm, |kind| {
            keys::check_raw(raw, kind).map(|()| raw.to_vec())
        })
    }

    /// Whether `a` and `b` are the same bytes. Bytes of the same length are compared in
    /// constant time; a difference in length is told at once (the length is not secret).
    #[pascal_function]
    pub fn equal_bytes(a: &[u8], b: &[u8]) -> bool {
        a.len() == b.len() && bool::from(a.ct_eq(b))
    }

    /// Whether `a` and `b` are the same string: their UTF-16 code units are compared as
    /// `equal_bytes` compares bytes, so that the answer is that of `=` (an unpaired surrogate is
    /// compared as it is, not as U+FFFD).
    #[pascal_function]
    pub fn equal_text(a: PasStr<'_>, b: PasStr<'_>) -> bool {
        fn units(s: &PasStr<'_>) -> Vec<u8> {
            s.units().flat_map(u16::to_le_bytes).collect()
        }
        a.len() == b.len() && equal_bytes(&units(&a), &units(&b))
    }
}

#[cfg(test)]
mod tests {
    use super::native::{open_sealed, seal_with_nonce};
    use ring::aead;

    fn hex(s: &str) -> Vec<u8> {
        (0..s.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&s[i..i + 2], 16).expect("the test vector is hex"))
            .collect()
    }

    fn key(algorithm: &'static aead::Algorithm, bytes: &[u8]) -> aead::LessSafeKey {
        aead::LessSafeKey::new(aead::UnboundKey::new(algorithm, bytes).expect("a 32-byte key"))
    }

    /// Seals `plain` under the fixed nonce and checks the sealed form is the nonce followed by
    /// `expected` (ciphertext and tag), then that it opens back to `plain`.
    fn known_answer(
        algorithm: &'static aead::Algorithm,
        key_hex: &str,
        nonce_hex: &str,
        plain: &[u8],
        aad_hex: &str,
        expected: &str,
    ) {
        let key = key(algorithm, &hex(key_hex));
        let nonce: [u8; 12] = hex(nonce_hex).try_into().expect("a 96-bit nonce");
        let aad = hex(aad_hex);
        let sealed = seal_with_nonce(&key, nonce, plain, &aad).expect("sealing succeeds");
        assert_eq!(sealed[..12], nonce);
        assert_eq!(sealed[12..], hex(expected)[..]);
        assert_eq!(open_sealed(&key, &sealed, &aad).as_deref(), Some(plain));
    }

    // The example of RFC 8439 2.8.2 (ChaCha20-Poly1305), through the layout of `TAead`.
    #[test]
    fn chacha20_poly1305_rfc8439_example() {
        known_answer(
            &aead::CHACHA20_POLY1305,
            "808182838485868788898a8b8c8d8e8f909192939495969798999a9b9c9d9e9f",
            "070000004041424344454647",
            b"Ladies and Gentlemen of the class of '99: If I could offer you only one tip for \
              the future, sunscreen would be it.",
            "50515253c0c1c2c3c4c5c6c7",
            "d31a8d34648e60db7b86afbc53ef7ec2a4aded51296e08fea9e2b5a736ee62d63dbea45e8ca96712\
             82fafb69da92728b1a71de0a9e060b2905d6a5b67ecd3b3692ddbd7f2d778b8c9803aee328091b58\
             fab324e4fad675945585808b4831d7bc3ff4def08e4b7a9de576d26586cec64b6116\
             1ae10b594f09e26a7e902ecbd0600691",
        );
    }

    // Test Case 16 of the GCM specification by McGrew and Viega (AES-256, 96-bit IV, with
    // associated data), through the layout of `TAead`.
    #[test]
    fn aes_256_gcm_test_case_16() {
        known_answer(
            &aead::AES_256_GCM,
            "feffe9928665731c6d6a8f9467308308feffe9928665731c6d6a8f9467308308",
            "cafebabefacedbaddecaf888",
            &hex(
                "d9313225f88406e5a55909c5aff5269a86a7a9531534f7da2e4c303d8a318a72\
                 1c3c0c95956809532fcf0e2449a6b525b16aedf5aa0de657ba637b39",
            ),
            "feedfacedeadbeeffeedfacedeadbeefabaddad2",
            "522dc1f099567d07f47f37a32a84427d643a8cdcbfe5c0c97598a2bd2555d1aa\
             8cb08e48590dbb3da7b08b1056828838c5f61e6393ba7a0abcc9f662\
             76fc6ece0f4e1768cddf8853bb2d551b",
        );
    }
}
