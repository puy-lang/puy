//! The globs of `puy.toml` (`docs/spec/packages.md` 9.7, `docs/spec/fmt.md` 6.6): paths from the
//! package root with `/` between their parts.

/// Whether a glob matches a path (both with `/`): `*` and `?` within one part, `**` for any
/// number of parts. The wildcards match the names that start with `.` only when `hidden` (a part
/// written with the `.` matches them either way; `resources`, `docs/spec/build.md` 5.1).
fn glob_match_with(pattern: &str, path: &str, hidden: bool) -> bool {
    let visible = |name: &str| hidden || !name.starts_with('.');
    let parts = |p: &[&str], s: &[&str]| -> bool {
        fn go(p: &[&str], s: &[&str], visible: &dyn Fn(&str) -> bool) -> bool {
            match p.first() {
                None => s.is_empty(),
                Some(&"**") => (0..=s.len())
                    .any(|i| s[..i].iter().all(|x| visible(x)) && go(&p[1..], &s[i..], visible)),
                Some(first) => {
                    !s.is_empty()
                        && (first.starts_with('.') || visible(s[0]))
                        && part(first.as_bytes(), s[0].as_bytes())
                        && go(&p[1..], &s[1..], visible)
                }
            }
        }
        go(p, s, &visible)
    };
    fn part(p: &[u8], s: &[u8]) -> bool {
        match p.first() {
            None => s.is_empty(),
            Some(b'*') => (0..=s.len()).any(|i| part(&p[1..], &s[i..])),
            Some(b'?') => !s.is_empty() && part(&p[1..], &s[1..]),
            Some(c) => s.first() == Some(c) && part(&p[1..], &s[1..]),
        }
    }
    let p: Vec<&str> = pattern.trim_matches('/').split('/').collect();
    let s: Vec<&str> = path.split('/').collect();
    parts(&p, &s)
}

/// Whether a pattern names the file `rel`: the file itself or a directory it is under
/// (`include` / `exclude` of `[package]`, `exclude` of `[fmt]`).
pub(crate) fn names(pattern: &str, rel: &str) -> bool {
    names_with(pattern, rel, true)
}

/// [`names`], where the wildcards, and a directory for the files under it, name the names that
/// start with `.` only when `hidden` (`resources`; `docs/spec/build.md` 5.1).
pub(crate) fn names_with(pattern: &str, rel: &str, hidden: bool) -> bool {
    let mut at = rel.len();
    loop {
        if glob_match_with(pattern, &rel[..at], hidden)
            && (hidden || rel[at..].split('/').all(|x| !x.starts_with('.')))
        {
            return true;
        }
        match rel[..at].rfind('/') {
            Some(i) => at = i,
            None => return false,
        }
    }
}

/// Why `pattern` cannot be a pattern of `puy.toml`, or `None`: a path from the package root, with
/// `/` between parts that are neither empty, `.` nor `..` (a `/` at the end names a directory).
pub(crate) fn problem(pattern: &str) -> Option<&'static str> {
    if pattern.is_empty() {
        Some("it is empty")
    } else if pattern.starts_with('/') {
        Some("it must be a path from the package root, not an absolute path")
    } else if pattern.contains('\\') {
        Some("use `/` between the parts of the path")
    } else if pattern
        .strip_suffix('/')
        .unwrap_or(pattern)
        .split('/')
        .any(|p| p.is_empty() || p == "." || p == "..")
    {
        Some("a part of the path is empty, `.` or `..`")
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::{glob_match_with, names, problem};

    // `*` and `?` stay within a part; `**` spans any number of parts.
    #[test]
    fn globs() {
        for (pattern, path, matched) in [
            ("docs/*.md", "docs/a.md", true),
            ("docs/*.md", "docs/x/a.md", false),
            ("docs/**/*.md", "docs/a.md", true),
            ("docs/**/*.md", "docs/x/y/a.md", true),
            ("**/*.bin", "data/z.bin", true),
            ("README?", "README1", true),
            ("README?", "README", false),
        ] {
            assert_eq!(
                glob_match_with(pattern, path, true),
                matched,
                "{pattern} {path}"
            );
        }
    }

    // A pattern that names a directory names the files under it.
    #[test]
    fn directories_name_their_files() {
        assert!(names("src/internal", "src/internal/a/B.pas"));
        assert!(!names("src/internal", "src/internals.pas"));
    }

    // Patterns are paths from the package root without empty, `.` or `..` parts.
    #[test]
    fn wrong_patterns() {
        for (pattern, wrong) in [
            ("src/Generated/**", false),
            ("*.pas", false),
            ("", true),
            ("/src/a.pas", true),
            ("src\\a.pas", true),
            ("src//a.pas", true),
            ("./src", true),
            ("../x", true),
            ("src/", false),
            ("/", true),
        ] {
            assert_eq!(problem(pattern).is_some(), wrong, "{pattern}");
        }
    }
}
