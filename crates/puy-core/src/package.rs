//! The rules of packages that both `puy` and the Playground follow (`docs/spec/packages.md`):
//! the editions and the form of a package name. The Playground writes the `puy.toml` of the projects it exports
//! (`docs/spec/playground.md` 8), and `puy` reads it.

/// The editions this puy knows, oldest first (requirements §9.9).
pub const EDITIONS: &[&str] = &["2027"];

/// Why a package name is not right (`docs/spec/packages.md` 3.1).
#[derive(Debug, PartialEq, Eq)]
pub enum NameError {
    /// Not of the form.
    Form,
    /// `puy`, `system` or `xml` (as the owner or as a name without one).
    Reserved,
}

/// The names reserved as owners and as names without an owner (`docs/spec/packages.md` 3.1).
const RESERVED_NAMES: &[&str] = &["puy", "system", "xml"];

/// Checks the form of a package name: `@owner/name` or `name` (`docs/spec/packages.md` 3.1).
pub fn check_name(name: &str) -> Result<(), NameError> {
    fn part(p: &str) -> bool {
        (1..=64).contains(&p.len())
            && p.split('-').all(|w| {
                w.as_bytes().first().is_some_and(u8::is_ascii_lowercase)
                    && w.bytes()
                        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
            })
    }
    let (owner, rest) = match name.strip_prefix('@') {
        Some(scoped) => match scoped.split_once('/') {
            Some((owner, rest)) => (Some(owner), rest),
            None => return Err(NameError::Form),
        },
        None => (None, name),
    };
    if !owner.is_none_or(part) || !part(rest) {
        return Err(NameError::Form);
    }
    if RESERVED_NAMES.contains(&owner.unwrap_or(rest)) {
        return Err(NameError::Reserved);
    }
    Ok(())
}
