//! The Rust part of `System.Hash`: the unit `System.Hash.Native`, which the Pascal unit uses in
//! its `implementation` part (specification: `docs/spec/stdlib/System.Hash/README.md`).
//!
//! MD5 comes from `md-5`, SHA-1 and SHA-2 from `ring` (`docs/design/crypto.md` 3.1, 4.1). The
//! Pascal records hold a `TDigestState` and copy it before they change it while another record
//! shares it (copy on write; `docs/design/crypto.md` 4.3).

#[puy_ext::pascal_module(unit = "System.Hash.Native")]
pub mod native {
    use md5::Digest as _;
    use puy_ext::prelude::*;
    use ring::{digest, hmac};

    /// The algorithms, by the number the Pascal unit passes (`docs/spec/stdlib/System.Hash`).
    #[derive(Clone, Copy)]
    enum Algorithm {
        Md5,
        Sha1,
        Sha256,
        Sha384,
        Sha512,
        Sha512_256,
    }

    impl Algorithm {
        fn from_number(n: u8) -> Result<Algorithm, PasError> {
            Ok(match n {
                0 => Algorithm::Md5,
                1 => Algorithm::Sha1,
                2 => Algorithm::Sha256,
                3 => Algorithm::Sha384,
                4 => Algorithm::Sha512,
                5 => Algorithm::Sha512_256,
                _ => return Err(PasError::argument("unknown hash algorithm")),
            })
        }

        /// The algorithm of `ring`, for all but MD5.
        fn ring(self) -> Option<&'static digest::Algorithm> {
            match self {
                Algorithm::Md5 => None,
                Algorithm::Sha1 => Some(&digest::SHA1_FOR_LEGACY_USE_ONLY),
                Algorithm::Sha256 => Some(&digest::SHA256),
                Algorithm::Sha384 => Some(&digest::SHA384),
                Algorithm::Sha512 => Some(&digest::SHA512),
                Algorithm::Sha512_256 => Some(&digest::SHA512_256),
            }
        }

        /// The HMAC of `ring`, for the algorithms it has one for.
        fn ring_hmac(self) -> Option<hmac::Algorithm> {
            match self {
                Algorithm::Sha1 => Some(hmac::HMAC_SHA1_FOR_LEGACY_USE_ONLY),
                Algorithm::Sha256 => Some(hmac::HMAC_SHA256),
                Algorithm::Sha384 => Some(hmac::HMAC_SHA384),
                Algorithm::Sha512 => Some(hmac::HMAC_SHA512),
                Algorithm::Md5 | Algorithm::Sha512_256 => None,
            }
        }

        /// The size of the block the algorithm works on, in bytes.
        fn block_len(self) -> usize {
            match self.ring() {
                Some(a) => a.block_len(),
                None => 64,
            }
        }
    }

    /// The state of a hash in progress.
    #[derive(Clone)]
    enum State {
        Md5(md5::Md5),
        Ring(digest::Context),
    }

    impl State {
        fn new(algorithm: Algorithm) -> State {
            match algorithm.ring() {
                Some(a) => State::Ring(digest::Context::new(a)),
                None => State::Md5(md5::Md5::new()),
            }
        }

        fn update(&mut self, data: &[u8]) {
            match self {
                State::Md5(s) => s.update(data),
                State::Ring(s) => s.update(data),
            }
        }

        /// The hash of the data so far, leaving the state as it is.
        fn finish(&self) -> Vec<u8> {
            match self {
                State::Md5(s) => s.clone().finalize().to_vec(),
                State::Ring(s) => s.clone().finish().as_ref().to_vec(),
            }
        }
    }

    /// The hash of `data` in one go.
    fn hash(algorithm: Algorithm, data: &[u8]) -> Vec<u8> {
        let mut state = State::new(algorithm);
        state.update(data);
        state.finish()
    }

    /// The first `count` bytes of `data` (the Pascal unit checks the length first;
    /// `EArgumentException` outside `0..=len`).
    fn prefix(data: &[u8], count: i32) -> Result<&[u8], PasError> {
        usize::try_from(count)
            .ok()
            .and_then(|n| data.get(..n))
            .ok_or_else(|| PasError::argument("length is out of range"))
    }

    #[pascal_class(name = "TDigestState")]
    pub struct DigestState {
        state: State,
    }

    #[pascal_methods]
    impl DigestState {
        /// A new state of the algorithm numbered `algorithm`.
        #[pascal_constructor]
        pub fn new(algorithm: u8) -> Result<Self, PasError> {
            Ok(Self {
                state: State::new(Algorithm::from_number(algorithm)?),
            })
        }

        /// Whether no other variable holds this state than the one the caller passed it from
        /// (`PasObj::is_unique`).
        pub fn is_unique(this: PasObj<Self>, ctx: &mut CallCtx<'_>) -> bool {
            this.is_unique(ctx)
        }

        /// A new state with the same data hashed so far.
        pub fn clone_state(&self) -> Self {
            Self {
                state: self.state.clone(),
            }
        }

        /// Hashes the first `count` bytes of `data`.
        pub fn update(&mut self, data: &[u8], count: i32) -> Result<(), PasError> {
            self.state.update(prefix(data, count)?);
            Ok(())
        }

        /// The hash of the data so far; the state goes on as it is.
        pub fn finish(&self) -> Vec<u8> {
            self.state.finish()
        }
    }

    /// The hash of `data` with the algorithm numbered `algorithm`.
    #[pascal_function]
    pub fn hash_bytes(algorithm: u8, data: &[u8]) -> Result<Vec<u8>, PasError> {
        Ok(hash(Algorithm::from_number(algorithm)?, data))
    }

    /// The HMAC (RFC 2104) of `data` with `key` and the algorithm numbered `algorithm`: that of
    /// `ring` where it has one, otherwise built on the hash (MD5, SHA-512/256).
    #[pascal_function]
    pub fn hmac_bytes(algorithm: u8, data: &[u8], key: &[u8]) -> Result<Vec<u8>, PasError> {
        let algorithm = Algorithm::from_number(algorithm)?;
        if let Some(a) = algorithm.ring_hmac() {
            return Ok(hmac::sign(&hmac::Key::new(a, key), data).as_ref().to_vec());
        }
        let block = algorithm.block_len();
        let mut padded = if key.len() > block {
            hash(algorithm, key)
        } else {
            key.to_vec()
        };
        padded.resize(block, 0);
        let mut inner = State::new(algorithm);
        inner.update(&padded.iter().map(|b| b ^ 0x36).collect::<Vec<u8>>());
        inner.update(data);
        let mut outer = State::new(algorithm);
        outer.update(&padded.iter().map(|b| b ^ 0x5c).collect::<Vec<u8>>());
        outer.update(&inner.finish());
        Ok(outer.finish())
    }
}
