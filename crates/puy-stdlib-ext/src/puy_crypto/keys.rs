//! The forms of the keys of the signatures of `Puy.Crypto` (`docs/spec/stdlib/Puy.Crypto/README.md`
//! 11.3): reading and writing PKCS#8, SPKI and PEM, and wrapping the older forms (PKCS#1 for RSA,
//! SEC1 for EC) in PKCS#8. Only the structure is read here; `ring` checks the key itself.
//!
//! The DER is read and written by hand: the structures are a few fixed sequences, so a small
//! reader of tags and lengths is enough and adds no dependency.

use super::password::{b64_decode, b64_encode};

/// The kinds of keys, which the algorithms of `TSignatureAlgorithm` map to.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Kind {
    Ed25519,
    P256,
    P384,
    Rsa,
}

impl Kind {
    /// The name of the kind in the reasons of errors.
    pub(super) fn name(self) -> &'static str {
        match self {
            Kind::Ed25519 => "an Ed25519 key",
            Kind::P256 => "an ECDSA P-256 key",
            Kind::P384 => "an ECDSA P-384 key",
            Kind::Rsa => "an RSA key",
        }
    }

    /// The `AlgorithmIdentifier` of keys of this kind (RFC 8410 3, RFC 5480 2.1.1, RFC 8017 A.1).
    fn algorithm_identifier(self) -> Vec<u8> {
        let mut content = tlv(OID, self.oid());
        match self {
            Kind::Ed25519 => {}
            Kind::P256 => content.extend(tlv(OID, OID_P256)),
            Kind::P384 => content.extend(tlv(OID, OID_P384)),
            Kind::Rsa => content.extend(tlv(NULL, &[])),
        }
        tlv(SEQUENCE, &content)
    }

    fn oid(self) -> &'static [u8] {
        match self {
            Kind::Ed25519 => OID_ED25519,
            Kind::P256 | Kind::P384 => OID_EC_PUBLIC_KEY,
            Kind::Rsa => OID_RSA_ENCRYPTION,
        }
    }

    /// The length of a public key of this kind as `FromRaw` takes it (the uncompressed point for
    /// ECDSA), or `None` for RSA, whose raw form is a DER structure.
    fn raw_length(self) -> Option<usize> {
        match self {
            Kind::Ed25519 => Some(32),
            Kind::P256 => Some(65),
            Kind::P384 => Some(97),
            Kind::Rsa => None,
        }
    }
}

// The tags of DER (X.690 8)
const INTEGER: u8 = 0x02;
const BIT_STRING: u8 = 0x03;
const OCTET_STRING: u8 = 0x04;
const NULL: u8 = 0x05;
const OID: u8 = 0x06;
const SEQUENCE: u8 = 0x30;
/// `[0]` of the `ECPrivateKey` of SEC1 (the curve)
const EC_PARAMETERS: u8 = 0xa0;

// The object identifiers, as the content of their DER
/// 1.3.101.112 (RFC 8410)
const OID_ED25519: &[u8] = &[0x2b, 0x65, 0x70];
/// 1.2.840.10045.2.1 (RFC 5480)
const OID_EC_PUBLIC_KEY: &[u8] = &[0x2a, 0x86, 0x48, 0xce, 0x3d, 0x02, 0x01];
/// 1.2.840.10045.3.1.7, secp256r1 (RFC 5480)
const OID_P256: &[u8] = &[0x2a, 0x86, 0x48, 0xce, 0x3d, 0x03, 0x01, 0x07];
/// 1.3.132.0.34, secp384r1 (RFC 5480)
const OID_P384: &[u8] = &[0x2b, 0x81, 0x04, 0x00, 0x22];
/// 1.2.840.113549.1.1.1 (RFC 8017)
const OID_RSA_ENCRYPTION: &[u8] = &[0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x01, 0x01];

/// The reason a DER structure is not one of the forms read here.
const MALFORMED: &str = "the DER is malformed";

/// `content` with the tag `tag` and the length in DER.
fn tlv(tag: u8, content: &[u8]) -> Vec<u8> {
    let len = content.len();
    let mut out = vec![tag];
    if len < 0x80 {
        out.push(len as u8);
    } else {
        let bytes = len.to_be_bytes();
        let skip = bytes.iter().take_while(|&&b| b == 0).count();
        out.push(0x80 | (bytes.len() - skip) as u8);
        out.extend_from_slice(&bytes[skip..]);
    }
    out.extend_from_slice(content);
    out
}

/// A reader of a sequence of DER values.
struct Der<'a>(&'a [u8]);

impl<'a> Der<'a> {
    /// The next value: its tag and content.
    fn any(&mut self) -> Result<(u8, &'a [u8]), &'static str> {
        let (&tag, rest) = self.0.split_first().ok_or(MALFORMED)?;
        let (&first, mut rest) = rest.split_first().ok_or(MALFORMED)?;
        let len = if first < 0x80 {
            usize::from(first)
        } else {
            // The long form, in the fewest bytes (DER), for lengths of 128 and more
            let count = usize::from(first & 0x7f);
            if count == 0 || count > 4 || rest.len() < count || rest[0] == 0 {
                return Err(MALFORMED);
            }
            let len = rest[..count]
                .iter()
                .fold(0usize, |n, &b| n << 8 | usize::from(b));
            rest = &rest[count..];
            if len < 0x80 {
                return Err(MALFORMED);
            }
            len
        };
        if rest.len() < len {
            return Err(MALFORMED);
        }
        let (content, rest) = rest.split_at(len);
        self.0 = rest;
        Ok((tag, content))
    }

    /// The content of the next value, which must have the tag `tag`.
    fn read(&mut self, tag: u8) -> Result<&'a [u8], &'static str> {
        match self.any()? {
            (t, content) if t == tag => Ok(content),
            _ => Err(MALFORMED),
        }
    }

    /// The content of the next value if it has the tag `tag`.
    fn optional(&mut self, tag: u8) -> Result<Option<&'a [u8]>, &'static str> {
        match self.0.first() {
            Some(&t) if t == tag => self.read(tag).map(Some),
            _ => Ok(None),
        }
    }

    /// The end of the values: nothing must follow.
    fn end(&self) -> Result<(), &'static str> {
        if self.0.is_empty() {
            Ok(())
        } else {
            Err(MALFORMED)
        }
    }
}

/// The content of the one value of `der`, which must have the tag `tag` and nothing after it.
fn whole(der: &[u8], tag: u8) -> Result<&[u8], &'static str> {
    let mut d = Der(der);
    let content = d.read(tag)?;
    d.end()?;
    Ok(content)
}

/// The kind of key the content of an `AlgorithmIdentifier` names.
fn kind_of(algorithm: &[u8]) -> Result<Kind, String> {
    let mut d = Der(algorithm);
    let oid = d.read(OID)?;
    let kind = if oid == OID_ED25519 {
        Kind::Ed25519
    } else if oid == OID_RSA_ENCRYPTION {
        // The parameters are NULL; some writers leave them out
        d.optional(NULL)?;
        Kind::Rsa
    } else if oid == OID_EC_PUBLIC_KEY {
        curve(d.read(OID)?)?
    } else {
        return Err("the key's algorithm is not supported".into());
    };
    d.end()?;
    Ok(kind)
}

/// The kind of key of the curve with the object identifier `oid`.
fn curve(oid: &[u8]) -> Result<Kind, String> {
    if oid == OID_P256 {
        Ok(Kind::P256)
    } else if oid == OID_P384 {
        Ok(Kind::P384)
    } else {
        Err("the key's curve is not supported (only P-256 and P-384)".into())
    }
}

/// An error unless `found` is `want`.
fn expect_kind(found: Kind, want: Kind) -> Result<(), String> {
    if found == want {
        Ok(())
    } else {
        Err(format!("the key is {}, not {}", found.name(), want.name()))
    }
}

/// Checks that `der` is a PKCS#8 private key (RFC 5958) of the kind `want`; `ring` reads the rest.
pub(super) fn check_pkcs8(der: &[u8], want: Kind) -> Result<(), String> {
    let mut d = Der(whole(der, SEQUENCE)?);
    d.read(INTEGER)?;
    let kind = kind_of(d.read(SEQUENCE)?)?;
    let private_key = d.read(OCTET_STRING)?;
    expect_kind(kind, want)?;
    if kind == Kind::Rsa {
        // The `RSAPrivateKey` (RFC 8017 A.1.2) starts with the version and the modulus. Its
        // size is told here: `ring` gives the same reasons for the size and for the exponent.
        let mut d = Der(whole(private_key, SEQUENCE)?);
        d.read(INTEGER)?;
        check_modulus(d.read(INTEGER)?, 2048..=4096)?;
    }
    Ok(())
}

/// A PKCS#8 private key of the kind `kind` holding the inner key `private_key`.
fn wrap_pkcs8(kind: Kind, private_key: &[u8]) -> Vec<u8> {
    let mut content = tlv(INTEGER, &[0]);
    content.extend(kind.algorithm_identifier());
    content.extend(tlv(OCTET_STRING, private_key));
    tlv(SEQUENCE, &content)
}

/// A PKCS#8 private key of an Ed25519 key with the seed `seed` (PKCS#8 v1, as RFC 8410 10.3 and
/// OpenSSL write it).
pub(super) fn ed25519_pkcs8(seed: &[u8]) -> Vec<u8> {
    wrap_pkcs8(Kind::Ed25519, &tlv(OCTET_STRING, seed))
}

/// The PKCS#8 form of the RSA private key `der` in PKCS#1 (RFC 8017 A.1.2).
fn pkcs1_to_pkcs8(der: &[u8]) -> Result<Vec<u8>, String> {
    whole(der, SEQUENCE)?;
    Ok(wrap_pkcs8(Kind::Rsa, der))
}

/// The PKCS#8 form of the EC private key `der` in SEC1 (RFC 5915), for the kind `want`. The
/// curve the key names, if it names one, must be the one of `want`; it moves to the algorithm of
/// the PKCS#8 and is dropped from the inner key (RFC 5915 3; as OpenSSL writes it).
fn sec1_to_pkcs8(der: &[u8], want: Kind) -> Result<Vec<u8>, String> {
    let mut d = Der(whole(der, SEQUENCE)?);
    let mut inner = tlv(INTEGER, d.read(INTEGER)?);
    inner.extend(tlv(OCTET_STRING, d.read(OCTET_STRING)?));
    let kind = match d.optional(EC_PARAMETERS)? {
        Some(parameters) => curve(whole(parameters, OID)?)?,
        // Without the curve, the key is taken to be on the curve of `want`
        None if matches!(want, Kind::P256 | Kind::P384) => want,
        None => return Err(format!("the key is an ECDSA key, not {}", want.name())),
    };
    expect_kind(kind, want)?;
    // The public key (`[1]`), which `ring` needs, and anything else after the curve
    while !d.0.is_empty() {
        let (tag, content) = d.any()?;
        inner.extend(tlv(tag, content));
    }
    Ok(wrap_pkcs8(kind, &tlv(SEQUENCE, &inner)))
}

/// Checks the raw public key `raw` of the kind `kind` (`TVerifyingKey.FromRaw`).
pub(super) fn check_raw(raw: &[u8], kind: Kind) -> Result<(), String> {
    let curve = match kind {
        Kind::Ed25519 if raw.len() == 32 => return Ok(()),
        Kind::Ed25519 => {
            return Err(format!(
                "an Ed25519 public key has 32 bytes, found {}",
                raw.len()
            ))
        }
        Kind::Rsa => return check_rsa_public(raw),
        Kind::P256 => "P-256",
        Kind::P384 => "P-384",
    };
    let len = kind.raw_length().expect("a curve has a fixed length");
    if raw.len() == len && raw[0] == 0x04 {
        Ok(())
    } else {
        Err(format!(
            "a {curve} public key is an uncompressed point: 04 and {} bytes",
            len - 1
        ))
    }
}

/// Checks that `der` is an `RSAPublicKey` (PKCS#1, RFC 8017 A.1.1) whose modulus has 2048 to
/// 8192 bits (the sizes `ring` verifies).
fn check_rsa_public(der: &[u8]) -> Result<(), String> {
    let mut d = Der(whole(der, SEQUENCE)?);
    let modulus = d.read(INTEGER)?;
    d.read(INTEGER)?;
    d.end()?;
    check_modulus(modulus, 2048..=8192)
}

/// Checks that the content of the INTEGER `modulus` has a number of bits in `range`.
fn check_modulus(modulus: &[u8], range: std::ops::RangeInclusive<usize>) -> Result<(), String> {
    // A positive INTEGER starts with a 0 byte when its high bit is set
    let modulus = match modulus {
        [0, rest @ ..] => rest,
        m => m,
    };
    let bits = match modulus.first() {
        Some(&b) => modulus.len() * 8 - b.leading_zeros() as usize,
        None => 0,
    };
    if range.contains(&bits) {
        Ok(())
    } else {
        Err(format!(
            "the RSA key has {bits} bits, not {} to {}",
            range.start(),
            range.end()
        ))
    }
}

/// The raw public key of the SPKI (RFC 5280 4.1.2.7) `der`, of the kind `want`.
pub(super) fn spki_to_raw(der: &[u8], want: Kind) -> Result<Vec<u8>, String> {
    let mut d = Der(whole(der, SEQUENCE)?);
    let kind = kind_of(d.read(SEQUENCE)?)?;
    let bits = d.read(BIT_STRING)?;
    d.end()?;
    expect_kind(kind, want)?;
    // The first byte of a BIT STRING counts the unused bits of the last byte: none for a key
    let raw = match bits {
        [0, raw @ ..] => raw,
        _ => return Err(MALFORMED.into()),
    };
    check_raw(raw, kind)?;
    Ok(raw.to_vec())
}

/// The SPKI of the raw public key `raw` of the kind `kind`.
pub(super) fn raw_to_spki(raw: &[u8], kind: Kind) -> Vec<u8> {
    let mut bits = vec![0];
    bits.extend_from_slice(raw);
    let mut content = kind.algorithm_identifier();
    content.extend(tlv(BIT_STRING, &bits));
    tlv(SEQUENCE, &content)
}

/// The PEM labels of private keys `FromPem` reads; `to_pem` writes the first.
const PRIVATE_LABELS: [&str; 3] = ["PRIVATE KEY", "RSA PRIVATE KEY", "EC PRIVATE KEY"];
/// The PEM labels of public keys `FromPem` reads; `to_pem` writes the first.
const PUBLIC_LABELS: [&str; 2] = ["PUBLIC KEY", "RSA PUBLIC KEY"];

/// A block of PEM (RFC 7468): its label and the lines between the boundaries.
struct Block<'a> {
    label: &'a str,
    body: Vec<&'a str>,
}

/// The blocks of PEM in `text`, in order. Text outside the blocks is skipped (RFC 7468 2).
fn blocks(text: &str) -> Result<Vec<Block<'_>>, String> {
    let mut out = Vec::new();
    let mut lines = text.lines().map(str::trim);
    while let Some(line) = lines.next() {
        let Some(label) = line
            .strip_prefix("-----BEGIN ")
            .and_then(|l| l.strip_suffix("-----"))
        else {
            continue;
        };
        let end = format!("-----END {label}-----");
        let mut body = Vec::new();
        loop {
            match lines.next() {
                Some(l) if l == end => break,
                Some(l) => body.push(l),
                None => return Err(format!("the PEM block {label} has no end")),
            }
        }
        out.push(Block { label, body });
    }
    Ok(out)
}

/// The bytes of the body of the block `block`: Base64 with padding (RFC 7468 3).
fn block_bytes(block: &Block<'_>) -> Result<Vec<u8>, String> {
    // The headers of the older encrypted forms (`Proc-Type: 4,ENCRYPTED`, RFC 1421)
    if block.body.iter().any(|l| l.contains(':')) {
        return Err(if block.body.iter().any(|l| l.contains("ENCRYPTED")) {
            "encrypted private keys are not supported".into()
        } else {
            format!("the PEM block {} has headers", block.label)
        });
    }
    let text: String = block.body.concat();
    let malformed = || format!("the Base64 of the PEM block {} is malformed", block.label);
    if !text.len().is_multiple_of(4) {
        return Err(malformed());
    }
    let unpadded = text.trim_end_matches('=');
    if text.len() - unpadded.len() > 2 {
        return Err(malformed());
    }
    b64_decode(unpadded).ok_or_else(malformed)
}

/// The first block of `text` whose label is one of `labels`, as its label and its bytes.
fn find<'a>(text: &'a str, labels: &[&str], what: &str) -> Result<(&'a str, Vec<u8>), String> {
    let blocks = blocks(text)?;
    if let Some(block) = blocks.iter().find(|b| labels.contains(&b.label)) {
        return Ok((block.label, block_bytes(block)?));
    }
    if blocks.iter().any(|b| b.label == "ENCRYPTED PRIVATE KEY") {
        return Err("encrypted private keys are not supported".into());
    }
    match blocks.first() {
        Some(b) => Err(format!("no PEM block of {what} (found {})", b.label)),
        None => Err(format!("no PEM block of {what}")),
    }
}

/// The PKCS#8 private key of the kind `want` in the PEM `text`: `PRIVATE KEY` (PKCS#8),
/// `RSA PRIVATE KEY` (PKCS#1) or `EC PRIVATE KEY` (SEC1).
pub(super) fn private_from_pem(text: &str, want: Kind) -> Result<Vec<u8>, String> {
    let (label, der) = find(text, &PRIVATE_LABELS, "a private key")?;
    let pkcs8 = match label {
        "RSA PRIVATE KEY" => {
            expect_kind(Kind::Rsa, want)?;
            pkcs1_to_pkcs8(&der)?
        }
        "EC PRIVATE KEY" => sec1_to_pkcs8(&der, want)?,
        _ => der,
    };
    check_pkcs8(&pkcs8, want)?;
    Ok(pkcs8)
}

/// The raw public key of the kind `want` in the PEM `text`: `PUBLIC KEY` (SPKI) or
/// `RSA PUBLIC KEY` (PKCS#1).
pub(super) fn public_from_pem(text: &str, want: Kind) -> Result<Vec<u8>, String> {
    let (label, der) = find(text, &PUBLIC_LABELS, "a public key")?;
    if label == "RSA PUBLIC KEY" {
        expect_kind(Kind::Rsa, want)?;
        check_raw(&der, Kind::Rsa)?;
        Ok(der)
    } else {
        spki_to_raw(&der, want)
    }
}

/// `der` in PEM with the label `PRIVATE KEY` (`private`) or `PUBLIC KEY`: lines of 64 characters
/// ending in LF (RFC 7468 2).
pub(super) fn to_pem(der: &[u8], private: bool) -> String {
    let label = if private { PRIVATE_LABELS[0] } else { PUBLIC_LABELS[0] };
    let mut b64 = b64_encode(der);
    while !b64.len().is_multiple_of(4) {
        b64.push('=');
    }
    let mut out = format!("-----BEGIN {label}-----\n");
    for line in b64.as_bytes().chunks(64) {
        out.push_str(std::str::from_utf8(line).expect("Base64 is ASCII"));
        out.push('\n');
    }
    out.push_str(&format!("-----END {label}-----\n"));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(s: &str) -> Vec<u8> {
        (0..s.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&s[i..i + 2], 16).expect("the test value is hex"))
            .collect()
    }

    // The lengths of DER: the short form below 128, the long form in the fewest bytes above.
    #[test]
    fn der_lengths_round_trip() {
        for len in [0usize, 1, 127, 128, 255, 256, 65535, 65536] {
            let content = vec![7u8; len];
            let der = tlv(OCTET_STRING, &content);
            let mut d = Der(&der);
            assert_eq!(d.read(OCTET_STRING), Ok(&content[..]), "{len}");
            assert_eq!(d.end(), Ok(()), "{len}");
        }
        // 0x81 0x05: a length below 128 in the long form is not DER
        assert_eq!(Der(&[0x04, 0x81, 0x05, 1, 2, 3, 4, 5]).any(), Err(MALFORMED));
        // A length past the end
        assert_eq!(Der(&[0x04, 0x03, 1, 2]).any(), Err(MALFORMED));
    }

    // The Ed25519 key of RFC 8410 10.3, read and written in the forms of Puy.
    #[test]
    fn ed25519_pkcs8_of_rfc8410() {
        let seed = hex("d4ee72dbf913584ad5b6d8f1f769f8ad3afe7c28cbf1d4fbe097a88f44755842");
        assert_eq!(
            ed25519_pkcs8(&seed),
            hex("302e020100300506032b657004220420d4ee72dbf913584ad5b6d8f1f769f8ad3afe7c28cbf1d4fbe097a88f44755842")
        );
        assert_eq!(check_pkcs8(&ed25519_pkcs8(&seed), Kind::Ed25519), Ok(()));
        assert_eq!(
            check_pkcs8(&ed25519_pkcs8(&seed), Kind::Rsa),
            Err("the key is an Ed25519 key, not an RSA key".into())
        );
    }

    // The SPKI of the public key of RFC 8410 10.1, both ways.
    #[test]
    fn ed25519_spki_of_rfc8410() {
        let spki = hex(
            "302a300506032b657003210019bf44096984cdfe8541bac167dc3b96c85086aa30b6b6cb0c5c38ad703166e1",
        );
        let raw = spki_to_raw(&spki, Kind::Ed25519).expect("the SPKI of RFC 8410 reads");
        assert_eq!(
            raw,
            hex("19bf44096984cdfe8541bac167dc3b96c85086aa30b6b6cb0c5c38ad703166e1")
        );
        assert_eq!(raw_to_spki(&raw, Kind::Ed25519), spki);
        assert_eq!(
            spki_to_raw(&spki, Kind::P256),
            Err("the key is an Ed25519 key, not an ECDSA P-256 key".into())
        );
    }

    // PEM: the lines of 64 characters, the padding, and reading back what is written.
    #[test]
    fn pem_round_trip() {
        for len in [0usize, 1, 2, 3, 47, 48, 49, 100] {
            let der: Vec<u8> = (0..len as u8).collect();
            let pem = to_pem(&der, false);
            assert!(pem.lines().all(|l| l.len() <= 64), "{len}");
            let blocks = blocks(&pem).expect("the PEM reads");
            assert_eq!(blocks.len(), 1, "{len}");
            assert_eq!(blocks[0].label, "PUBLIC KEY", "{len}");
            assert_eq!(block_bytes(&blocks[0]), Ok(der), "{len}");
        }
    }

    // The reasons of PEM that is not read: no block, other blocks, encrypted keys, bad Base64.
    #[test]
    fn pem_reasons() {
        let cases = [
            ("", "no PEM block of a private key"),
            (
                "-----BEGIN CERTIFICATE-----\nAAAA\n-----END CERTIFICATE-----\n",
                "no PEM block of a private key (found CERTIFICATE)",
            ),
            (
                "-----BEGIN ENCRYPTED PRIVATE KEY-----\nAAAA\n-----END ENCRYPTED PRIVATE KEY-----\n",
                "encrypted private keys are not supported",
            ),
            (
                "-----BEGIN RSA PRIVATE KEY-----\nProc-Type: 4,ENCRYPTED\nDEK-Info: AES-128-CBC,00\n\nAAAA\n-----END RSA PRIVATE KEY-----\n",
                "encrypted private keys are not supported",
            ),
            (
                "-----BEGIN PRIVATE KEY-----\nAAA\n-----END PRIVATE KEY-----\n",
                "the Base64 of the PEM block PRIVATE KEY is malformed",
            ),
            (
                "-----BEGIN PRIVATE KEY-----\nAAAA\n",
                "the PEM block PRIVATE KEY has no end",
            ),
        ];
        for (idx, (pem, reason)) in cases.iter().enumerate() {
            assert_eq!(
                private_from_pem(pem, Kind::Ed25519),
                Err(reason.to_string()),
                "{idx}"
            );
        }
    }

    // The checks of raw public keys: the lengths, the uncompressed point and the RSA sizes.
    #[test]
    fn raw_public_key_checks() {
        assert_eq!(check_raw(&[0; 32], Kind::Ed25519), Ok(()));
        assert_eq!(
            check_raw(&[0; 31], Kind::Ed25519),
            Err("an Ed25519 public key has 32 bytes, found 31".into())
        );
        let mut point = vec![4u8; 65];
        assert_eq!(check_raw(&point, Kind::P256), Ok(()));
        point[0] = 2;
        assert_eq!(
            check_raw(&point, Kind::P256),
            Err("a P-256 public key is an uncompressed point: 04 and 64 bytes".into())
        );
        assert_eq!(
            check_raw(&[4; 65], Kind::P384),
            Err("a P-384 public key is an uncompressed point: 04 and 96 bytes".into())
        );
        // An RSAPublicKey with a modulus of 1024 bits
        let mut modulus = vec![0, 0x80];
        modulus.extend([0; 127]);
        let mut content = tlv(INTEGER, &modulus);
        content.extend(tlv(INTEGER, &[1, 0, 1]));
        assert_eq!(
            check_raw(&tlv(SEQUENCE, &content), Kind::Rsa),
            Err("the RSA key has 1024 bits, not 2048 to 8192".into())
        );
    }
}
