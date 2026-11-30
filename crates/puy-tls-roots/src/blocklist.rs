//! The TLS blocklist file format (`docs/design/net.md` 12.6). Shared by the build script,
//! which embeds the bundled list, and by the runtime, which reads lists added by the user.

/// A SHA-256 fingerprint.
pub type Fingerprint = [u8; 32];

/// The entries of one blocklist file.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Blocklist {
    pub version: String,
    /// Fingerprints of DER certificates.
    pub certificates: Vec<Fingerprint>,
    /// Fingerprints of DER SubjectPublicKeyInfo values.
    pub public_keys: Vec<Fingerprint>,
}

/// Parses a blocklist: a `version <name>` line, then `cert <sha256>` and `spki <sha256>`
/// lines. `#` starts a comment and blank lines are ignored. The error names the line.
pub fn parse(text: &str) -> Result<Blocklist, String> {
    let mut list = Blocklist::default();
    let mut has_version = false;
    for (index, line) in text.lines().enumerate() {
        let line = line.split_once('#').map_or(line, |(entry, _)| entry).trim();
        if line.is_empty() {
            continue;
        }
        let number = index + 1;
        let mut words = line.split_whitespace();
        let (Some(keyword), Some(value), None) = (words.next(), words.next(), words.next()) else {
            return Err(format!("line {number}: expected a keyword and one value"));
        };
        match keyword {
            "version" if !has_version => {
                list.version = value.to_owned();
                has_version = true;
            }
            "version" => return Err(format!("line {number}: a second version line")),
            _ if !has_version => {
                return Err(format!(
                    "line {number}: the first entry must be a version line"
                ));
            }
            "cert" | "spki" => {
                let hash = parse_fingerprint(value)
                    .ok_or_else(|| format!("line {number}: `{value}` is not a SHA-256 in hex"))?;
                if keyword == "cert" {
                    list.certificates.push(hash);
                } else {
                    list.public_keys.push(hash);
                }
            }
            _ => return Err(format!("line {number}: unknown keyword `{keyword}`")),
        }
    }
    if !has_version {
        return Err("the file has no version line".into());
    }
    Ok(list)
}

/// Parses 64 hexadecimal digits (either case).
pub fn parse_fingerprint(text: &str) -> Option<Fingerprint> {
    let bytes = text.as_bytes();
    if bytes.len() != 64 {
        return None;
    }
    let mut hash = [0; 32];
    let (pairs, _) = bytes.as_chunks::<2>();
    for (out, [high, low]) in hash.iter_mut().zip(pairs) {
        let digit = |b: u8| char::from(b).to_digit(16);
        *out = u8::try_from(digit(*high)? * 16 + digit(*low)?).ok()?;
    }
    Some(hash)
}
