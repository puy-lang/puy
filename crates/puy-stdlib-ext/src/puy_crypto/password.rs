//! The password hashes of `TPasswordHash` (`docs/spec/stdlib/Puy.Crypto/README.md` 10): Argon2
//! (RFC 9106) by the `argon2` crate, and the PHC strings that hold them, written and read here
//! (the crate's own PHC support would bring in two more crates; `docs/design/crypto.md` 3.1).

use super::native::{
    PASSWORD_MAX_ITERATIONS as MAX_ITERATIONS, PASSWORD_MAX_MEMORY_KIB as MAX_MEMORY_KIB,
    PASSWORD_MAX_PARALLELISM as MAX_PARALLELISM, PASSWORD_MEMORY_PER_LANE_KIB as PER_LANE_KIB,
};
use argon2::{Algorithm, Argon2, Params, Version};
use subtle::ConstantTimeEq as _;
/// The lengths of salt a PHC string may have, in bytes (8 is the smallest Argon2 allows).
const SALT_LENGTHS: std::ops::RangeInclusive<usize> = 8..=64;
/// The lengths of hash a PHC string may have, in bytes (4 is the smallest Argon2 allows).
const HASH_LENGTHS: std::ops::RangeInclusive<usize> = 4..=64;

/// What a PHC string of Argon2 holds.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Encoded {
    pub algorithm: Algorithm,
    pub version: Version,
    pub memory_kib: u32,
    pub iterations: u32,
    pub parallelism: u32,
    pub salt: Vec<u8>,
    pub hash: Vec<u8>,
}

/// The costs and lengths of a new hash, which the Pascal unit has checked against the limits.
#[derive(Clone, Copy)]
pub(super) struct Costs {
    pub memory_kib: u32,
    pub iterations: u32,
    pub parallelism: u32,
    pub hash_length: usize,
}

/// Argon2 of `password` with `salt` and the secret `secret` (empty for none), `hash_length`
/// bytes long. `associated_data` is only for the tests of RFC 9106: the Pascal unit passes none.
pub(super) fn compute(
    algorithm: Algorithm,
    version: Version,
    costs: Costs,
    password: &[u8],
    salt: &[u8],
    secret: &[u8],
    associated_data: &[u8],
) -> Result<Vec<u8>, String> {
    let mut builder = argon2::ParamsBuilder::new();
    builder
        .m_cost(costs.memory_kib)
        .t_cost(costs.iterations)
        .p_cost(costs.parallelism)
        .output_len(costs.hash_length);
    if !associated_data.is_empty() {
        builder.data(argon2::AssociatedData::new(associated_data).map_err(|e| e.to_string())?);
    }
    let params: Params = builder.build().map_err(|e| e.to_string())?;
    let context = if secret.is_empty() {
        Argon2::new(algorithm, version, params)
    } else {
        Argon2::new_with_secret(secret, algorithm, version, params).map_err(|e| e.to_string())?
    };
    let mut out = vec![0; costs.hash_length];
    context
        .hash_password_into(password, salt, &mut out)
        .map_err(|e| e.to_string())?;
    Ok(out)
}

/// The PHC string of an Argon2id hash of version 19.
pub(super) fn encode(costs: Costs, salt: &[u8], hash: &[u8]) -> String {
    format!(
        "$argon2id$v=19$m={},t={},p={}${}${}",
        costs.memory_kib,
        costs.iterations,
        costs.parallelism,
        b64_encode(salt),
        b64_encode(hash)
    )
}

/// Whether `password` with the secret `secret` gives the hash `encoded` holds, the hashes
/// compared in constant time.
pub(super) fn verify(encoded: &Encoded, password: &[u8], secret: &[u8]) -> Result<bool, String> {
    let costs = Costs {
        memory_kib: encoded.memory_kib,
        iterations: encoded.iterations,
        parallelism: encoded.parallelism,
        hash_length: encoded.hash.len(),
    };
    let hash = compute(
        encoded.algorithm,
        encoded.version,
        costs,
        password,
        &encoded.salt,
        secret,
        &[],
    )?;
    Ok(bool::from(hash.ct_eq(&encoded.hash)))
}

/// Reads a PHC string of Argon2: `$<algorithm>$v=<version>$m=<m>,t=<t>,p=<p>$<salt>$<hash>`,
/// the `v=` part optional (version 16 without it, as in the reference implementation). The
/// error tells what is wrong, without the string itself.
pub(super) fn decode(s: &str) -> Result<Encoded, String> {
    let rest = s
        .strip_prefix('$')
        .ok_or("it does not start with '$'")?;
    let mut fields: Vec<&str> = rest.split('$').collect();
    let algorithm = match fields.first().copied() {
        Some("argon2id") => Algorithm::Argon2id,
        Some("argon2i") => Algorithm::Argon2i,
        Some("argon2d") => Algorithm::Argon2d,
        _ => return Err("the algorithm is not argon2id, argon2i or argon2d".into()),
    };
    fields.remove(0);
    let version = match fields.first().and_then(|f| f.strip_prefix("v=")) {
        Some(v) => {
            fields.remove(0);
            match v {
                "19" => Version::V0x13,
                "16" => Version::V0x10,
                _ => return Err("the version is not 19 or 16".into()),
            }
        }
        None => Version::V0x10,
    };
    let [params, salt, hash] = fields[..] else {
        return Err("it does not have the parameters, the salt and the hash".into());
    };
    let mut values = params.split(',');
    let mut param = |name: &str, max: u32| -> Result<u32, String> {
        let value = values
            .next()
            .and_then(|p| p.strip_prefix(name))
            .and_then(|p| p.strip_prefix('='))
            .ok_or_else(|| "the parameters are not m, t and p in this order".to_string())?;
        let n = decimal(value).ok_or_else(|| format!("the parameter {name} is not a number"))?;
        if n == 0 || n > max {
            return Err(format!("the parameter {name} is out of range 1..{max}"));
        }
        Ok(n)
    };
    let memory_kib = param("m", MAX_MEMORY_KIB)?;
    let iterations = param("t", MAX_ITERATIONS)?;
    let parallelism = param("p", MAX_PARALLELISM)?;
    if values.next().is_some() {
        return Err("the parameters are not m, t and p in this order".into());
    }
    if memory_kib < PER_LANE_KIB * parallelism {
        return Err(format!("the parameter m is less than {PER_LANE_KIB} times p"));
    }
    let salt = b64_decode(salt).ok_or("the salt is not Base64")?;
    if !SALT_LENGTHS.contains(&salt.len()) {
        return Err(format!(
            "the salt is {} bytes, not {}..{}",
            salt.len(),
            SALT_LENGTHS.start(),
            SALT_LENGTHS.end()
        ));
    }
    let hash = b64_decode(hash).ok_or("the hash is not Base64")?;
    if !HASH_LENGTHS.contains(&hash.len()) {
        return Err(format!(
            "the hash is {} bytes, not {}..{}",
            hash.len(),
            HASH_LENGTHS.start(),
            HASH_LENGTHS.end()
        ));
    }
    Ok(Encoded {
        algorithm,
        version,
        memory_kib,
        iterations,
        parallelism,
        salt,
        hash,
    })
}

/// A decimal number of the PHC format: digits only, no leading zero but in `0`, at most 10.
fn decimal(s: &str) -> Option<u32> {
    if s.is_empty() || s.len() > 10 || !s.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    if s.len() > 1 && s.starts_with('0') {
        return None;
    }
    s.parse().ok()
}

/// The alphabet of the Base64 of PHC strings: the standard one (RFC 4648 4), written without `=`.
const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// `bytes` in the Base64 of PHC strings.
pub(super) fn b64_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = chunk
            .iter()
            .enumerate()
            .fold(0u32, |n, (i, &b)| n | u32::from(b) << (16 - 8 * i));
        // A chunk of k bytes gives k + 1 characters of 6 bits, from the high bits down
        for i in 0..=chunk.len() {
            let sextet = (n >> (18 - 6 * i)) & 0x3f;
            out.push(char::from(B64[sextet as usize]));
        }
    }
    out
}

/// The bytes of the Base64 of PHC strings `s`, or `None` when it has a character out of the
/// alphabet, a length no bytes give, or bits set after the last byte (each value has one form).
pub(super) fn b64_decode(s: &str) -> Option<Vec<u8>> {
    if s.len() % 4 == 1 {
        return None;
    }
    let mut out = Vec::with_capacity(s.len() * 3 / 4);
    for chunk in s.as_bytes().chunks(4) {
        let mut n = 0u32;
        for (i, &c) in chunk.iter().enumerate() {
            let sextet = B64.iter().position(|&b| b == c)?;
            n |= (sextet as u32) << (18 - 6 * i);
        }
        let count = chunk.len() - 1;
        // The bits below the last whole byte must be zero
        if n & ((1 << (24 - 8 * count)) - 1) != 0 {
            return None;
        }
        out.extend((0..count).map(|i| (n >> (16 - 8 * i)) as u8));
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(s: &str) -> Vec<u8> {
        let s: String = s.split_whitespace().collect();
        (0..s.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&s[i..i + 2], 16).expect("the test vector is hex"))
            .collect()
    }

    /// The example of RFC 9106 5 for `algorithm` (version 19): m=32, t=3, p=4, a password of 32
    /// bytes 01, a salt of 16 bytes 02, a secret of 8 bytes 03 and associated data of 12 bytes 04.
    fn rfc9106(algorithm: Algorithm) -> Vec<u8> {
        let costs = Costs {
            memory_kib: 32,
            iterations: 3,
            parallelism: 4,
            hash_length: 32,
        };
        compute(
            algorithm,
            Version::V0x13,
            costs,
            &[0x01; 32],
            &[0x02; 16],
            &[0x03; 8],
            &[0x04; 12],
        )
        .expect("the example's parameters are valid")
    }

    // RFC 9106 5.1: the tag of Argon2d.
    #[test]
    fn rfc9106_argon2d() {
        let tag = "51 2b 39 1b 6f 11 62 97 53 71 d3 09 19 73 42 94
                   f8 68 e3 be 39 84 f3 c1 a1 3a 4d b9 fa be 4a cb";
        assert_eq!(rfc9106(Algorithm::Argon2d), hex(tag));
    }

    // RFC 9106 5.2: the tag of Argon2i.
    #[test]
    fn rfc9106_argon2i() {
        let tag = "c8 14 d9 d1 dc 7f 37 aa 13 f0 d7 7f 24 94 bd a1
                   c8 de 6b 01 6d d3 88 d2 99 52 a4 c4 67 2b 6c e8";
        assert_eq!(rfc9106(Algorithm::Argon2i), hex(tag));
    }

    // RFC 9106 5.3: the tag of Argon2id.
    #[test]
    fn rfc9106_argon2id() {
        let tag = "0d 64 0d f5 8d 78 76 6c 08 c0 37 a3 4a 8b 53 c9
                   d0 1e f0 45 2d 75 b6 5e b5 25 20 e9 6b 01 e6 59";
        assert_eq!(rfc9106(Algorithm::Argon2id), hex(tag));
    }

    // Base64 without padding round-trips every length of a few bytes, and rejects the forms no
    // bytes give: one character left over, and bits set below the last byte.
    #[test]
    fn b64_round_trip_and_canonical_form() {
        let bytes: Vec<u8> = (0..=255).collect();
        for len in 0..8 {
            let encoded = b64_encode(&bytes[250 - len..250]);
            assert_eq!(encoded.len(), (4 * len).div_ceil(3), "{len}");
            assert_eq!(
                b64_decode(&encoded).as_deref(),
                Some(&bytes[250 - len..250]),
                "{len}"
            );
        }
        assert_eq!(b64_encode(b"somesalt"), "c29tZXNhbHQ");
        assert_eq!(b64_decode("c29tZXNhbHR"), None);
        assert_eq!(b64_decode("c29tZ"), None);
        assert_eq!(b64_decode("c29t=XNh"), None);
    }
}
