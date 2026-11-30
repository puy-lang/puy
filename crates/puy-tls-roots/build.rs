use std::io::{BufWriter, Write};
use std::path::PathBuf;

#[path = "src/blocklist.rs"]
mod blocklist;

fn main() -> std::io::Result<()> {
    let dir = PathBuf::from(std::env::var_os("OUT_DIR").expect("Cargo supplies OUT_DIR"));
    write_blocklist(&dir)?;
    #[cfg(feature = "fingerprints")]
    write_fingerprints(&dir)?;
    Ok(())
}

/// Embeds the bundled blocklist as arrays, leaving its comments out of the binary.
fn write_blocklist(dir: &std::path::Path) -> std::io::Result<()> {
    const SOURCE: &str = "data/tls-blocklist.txt";
    println!("cargo:rerun-if-changed={SOURCE}");
    println!("cargo:rerun-if-changed=src/blocklist.rs");
    let text = std::fs::read_to_string(SOURCE)?;
    let list = blocklist::parse(&text).unwrap_or_else(|e| panic!("{SOURCE}: {e}"));
    let mut output = BufWriter::new(std::fs::File::create(dir.join("blocklist.rs"))?);
    writeln!(output, "pub static VERSION: &str = {:?};", list.version)?;
    for (name, hashes) in [
        ("CERTIFICATES", &list.certificates),
        ("PUBLIC_KEYS", &list.public_keys),
    ] {
        writeln!(output, "pub static {name}: &[[u8; 32]] = &[")?;
        for hash in hashes {
            writeln!(output, "    {hash:?},")?;
        }
        writeln!(output, "];")?;
    }
    output.flush()
}

#[cfg(feature = "fingerprints")]
fn write_fingerprints(dir: &std::path::Path) -> std::io::Result<()> {
    use std::collections::HashMap;

    use ring::digest::{SHA256, digest};
    use webpki::anchor_from_trusted_cert;

    println!("cargo:rerun-if-changed=build.rs");
    let mut hashes = HashMap::new();
    for cert in webpki_root_certs::TLS_SERVER_ROOT_CERTS {
        let anchor = anchor_from_trusted_cert(cert).expect("invalid Mozilla root certificate");
        let key = (anchor.subject, anchor.subject_public_key_info);
        assert!(
            hashes.insert(key, digest(&SHA256, cert.as_ref())).is_none(),
            "duplicate Mozilla root subject and SPKI"
        );
    }

    let mut output = BufWriter::new(std::fs::File::create(dir.join("fingerprints.rs"))?);
    writeln!(output, "&[")?;
    for anchor in webpki_roots::TLS_SERVER_ROOTS {
        let key = (
            anchor.subject.clone(),
            anchor.subject_public_key_info.clone(),
        );
        let hash = hashes
            .get(&key)
            .expect("Mozilla root has no matching certificate by subject and SPKI");
        writeln!(output, "    {:?},", hash.as_ref())?;
    }
    writeln!(output, "]")?;
    output.flush()
}
