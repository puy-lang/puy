//! Metadata for Puy's TLS trust store: fingerprints of the bundled Mozilla roots and the
//! bundled blocklist.

pub mod blocklist;

/// SHA-256 fingerprints in the order of `webpki_roots::TLS_SERVER_ROOTS`.
#[cfg(feature = "fingerprints")]
pub static CERTIFICATE_SHA256: &[[u8; 32]] = include!(concat!(env!("OUT_DIR"), "/fingerprints.rs"));

#[cfg(feature = "pem")]
pub mod pem;

/// The blocklist generated from `data/tls-blocklist.txt` (`scripts/tls-blocklist.py`).
pub mod bundled_blocklist {
    include!(concat!(env!("OUT_DIR"), "/blocklist.rs"));
}

#[cfg(test)]
mod tests {
    use super::blocklist::{Blocklist, parse, parse_fingerprint};

    // The eight eMudhra intermediates blocked by browsers in October 2026 are bundled.
    #[test]
    fn bundled_list_has_emudhra_intermediates() {
        let expected = [
            "432ec25f0d28de9006d97bf752f17bbb2cd41f669933fcb072d9a1148d0261f3",
            "4b2460a466f95fd40113bcdcca2ceb29b3b093921de45474da7df48874c630b1",
            "9e39de2881273acc225a149c72ba3e0f51424963669ab633ee1dc7df5db067b4",
            "42c4accd12c4f59597925e1a08a7a90102608543809308d50ec427e118ba1493",
            "e7568fe6e12331f4fd7de61da4c7559d0f8eb192a218d4741a3ba75184333838",
            "98b896625c0c230adeec3eb2cf6aad5001ecf9156a68644e82374ce5833bc25b",
            "0164d7ceae5bb909c272af151ff44b1177ae9b47d9424b94f1d9558c30934d19",
            "cb6e15165ac802e9b3f993f16c25d41f4e81c21ebde71ae1b012ac00bf9c7c3f",
        ];
        for hex in expected {
            let hash = parse_fingerprint(hex).unwrap();
            assert!(
                super::bundled_blocklist::CERTIFICATES.contains(&hash),
                "{hex}"
            );
        }
    }

    // Entries follow the version line, and comments and both hex cases are accepted.
    #[test]
    fn parses_entries_and_comments() {
        let text = "# list\nversion 2026-11-29\n\ncert 00000000000000000000000000000000000000000000000000000000000000AB # x\nspki 0100000000000000000000000000000000000000000000000000000000000000\n";
        let mut cert = [0; 32];
        cert[31] = 0xab;
        let mut spki = [0; 32];
        spki[0] = 1;
        assert_eq!(
            parse(text),
            Ok(Blocklist {
                version: "2026-11-29".into(),
                certificates: vec![cert],
                public_keys: vec![spki],
            })
        );
    }

    // Each malformed file is rejected with the line that is wrong.
    #[test]
    fn rejects_malformed_lines() {
        let hash = "0".repeat(64);
        for (text, message) in [
            (String::new(), "the file has no version line"),
            (
                format!("cert {hash}\n"),
                "line 1: the first entry must be a version line",
            ),
            (
                "version 1\nversion 2\n".into(),
                "line 2: a second version line",
            ),
            (
                format!("version 1\nhash {hash}\n"),
                "line 2: unknown keyword `hash`",
            ),
            (
                "version 1\ncert abc\n".into(),
                "line 2: `abc` is not a SHA-256 in hex",
            ),
            (
                format!("version 1\ncert {hash} extra\n"),
                "line 2: expected a keyword and one value",
            ),
        ] {
            assert_eq!(parse(&text), Err(message.to_owned()), "{text}");
        }
    }
}
