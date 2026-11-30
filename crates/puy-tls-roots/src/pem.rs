//! Reading certificates and private keys from PEM text.

use rustls_pki_types::pem::{Error, PemObject};
use rustls_pki_types::{CertificateDer, PrivateKeyDer};

/// The DER certificates of the `CERTIFICATE` blocks in `text`, in order. Other blocks are
/// skipped. Fails when a block cannot be decoded, a certificate cannot be used as a trust
/// anchor, or there is no certificate. The messages do not depend on the parsing crates.
pub fn certificates(text: &str) -> Result<Vec<Vec<u8>>, String> {
    let mut certificates = Vec::new();
    for cert in blocks::<CertificateDer<'static>>(text) {
        let cert = cert?;
        webpki::anchor_from_trusted_cert(&cert).map_err(|_| {
            format!(
                "certificate {} cannot be read: it is not a valid X.509 certificate",
                certificates.len() + 1
            )
        })?;
        certificates.push(cert.to_vec());
    }
    if certificates.is_empty() {
        return Err("the PEM text contains no certificates".into());
    }
    Ok(certificates)
}

/// Reads exactly one PKCS#8, PKCS#1 or SEC1 private key. Other blocks are skipped.
pub fn private_key(text: &str) -> Result<PrivateKeyDer<'static>, String> {
    let mut blocks = blocks::<PrivateKeyDer<'static>>(text);
    let key = blocks
        .next()
        .transpose()?
        .ok_or_else(|| "the PEM text contains no private key".to_owned())?;
    if blocks.next().transpose()?.is_some() {
        return Err("the PEM text contains more than one private key".into());
    }
    Ok(key)
}

fn blocks<T: PemObject + 'static>(text: &str) -> impl Iterator<Item = Result<T, String>> + '_ {
    T::pem_slice_iter(text.as_bytes())
        .map(|block| block.map_err(|e| format!("the PEM text cannot be read: {}", pem_error(&e))))
}

fn pem_error(error: &Error) -> &'static str {
    match error {
        Error::MissingSectionEnd { .. } => "a block has no END line",
        Error::IllegalSectionStart { .. } => "a BEGIN line is malformed",
        Error::Base64Decode(_) => "a block is not valid base64",
        Error::SectionTooLarge => "a block is too large",
        _ => "the text is malformed",
    }
}

#[cfg(test)]
mod tests {
    use super::certificates;

    // Each malformed text has a fixed message.
    #[test]
    fn reports_malformed_pem() {
        let block = |body: &str| {
            format!("-----BEGIN CERTIFICATE-----\n{body}\n-----END CERTIFICATE-----\n")
        };
        for (text, message) in [
            (String::new(), "the PEM text contains no certificates"),
            (
                block("!!"),
                "the PEM text cannot be read: a block is not valid base64",
            ),
            (
                "-----BEGIN CERTIFICATE-----\nAAAA\n".into(),
                "the PEM text cannot be read: a block has no END line",
            ),
            (
                block("AAAA"),
                "certificate 1 cannot be read: it is not a valid X.509 certificate",
            ),
        ] {
            assert_eq!(certificates(&text), Err(message.to_owned()), "{text}");
        }
    }
}
