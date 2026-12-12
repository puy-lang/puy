//! Rewriting `puy.toml` as text (`docs/spec/packages.md` 9.6–9.7), using the byte offsets
//! `puy-toml` gives to preserve comments, blank lines and key order. Adding or removing a
//! dependency edits whole lines and refuses forms that span other entries. Moving a script's
//! inline metadata also edits individual path values.

use puy_core::diagnostics::json::json_string;
use puy_toml::{Item, Table, Value};
use std::ops::Range;

/// Why the text cannot be rewritten: an English reason and the place to edit by hand.
#[derive(Debug, PartialEq, Eq)]
pub struct EditError {
    pub range: Range<usize>,
    pub message: String,
}

/// The line of a key written as `key = value` on a line of its own: from the start of its line
/// to the end of the line where its value ends (its line break included). `None` for a key of
/// another form (dotted, in a header, inside an inline table).
fn entry_lines(src: &str, key: Range<usize>, value_at: usize) -> Option<Range<usize>> {
    let start = src[..key.start].rfind('\n').map_or(0, |i| i + 1);
    if !src[start..key.start]
        .bytes()
        .all(|b| b == b' ' || b == b'\t')
    {
        return None;
    }
    let after = src[key.end..].trim_start_matches([' ', '\t']);
    if !after.starts_with('=') {
        return None;
    }
    let end = value_end(src, value_at);
    Some(start..line_end(src, end))
}

/// The offset just after the line break of the line holding `at` (the end of the text when the
/// line has none).
fn line_end(src: &str, at: usize) -> usize {
    src[at..].find('\n').map_or(src.len(), |i| at + i + 1)
}

/// Where the TOML value starting at `at` ends: past its closing quote or bracket. A bare value
/// (a number, a boolean) ends on its line, which is all the callers need of it.
fn value_end(src: &str, at: usize) -> usize {
    let b = src.as_bytes();
    let mut i = at;
    let mut depth = 0usize;
    loop {
        let Some(&c) = b.get(i) else {
            return src.len();
        };
        match c {
            b'"' | b'\'' => i = string_end(src, i),
            b'[' | b'{' => {
                depth += 1;
                i += 1;
            }
            b']' | b'}' => {
                depth = depth.saturating_sub(1);
                i += 1;
                if depth == 0 {
                    return i;
                }
            }
            // A comment inside a multi-line array
            b'#' if depth > 0 => i = line_end(src, i),
            _ if depth == 0 => return i,
            _ => i += 1,
        }
    }
}

/// The text of the TOML value starting at `at` (as written, without what follows it on its
/// line).
pub fn value_text(src: &str, at: usize) -> &str {
    let end = value_end(src, at);
    if end > at {
        return &src[at..end];
    }
    // A bare value (a number, a boolean, a date) runs to a comment or the end of its line
    let line = &src[at..line_end(src, at)];
    line.split('#').next().unwrap_or("").trim_end()
}

/// The offset past the string starting with the quote at `at` (basic or literal, on one line or
/// several).
fn string_end(src: &str, at: usize) -> usize {
    let b = src.as_bytes();
    let q = b[at];
    let multi = b.get(at + 1) == Some(&q) && b.get(at + 2) == Some(&q);
    let mut i = at + if multi { 3 } else { 1 };
    while let Some(&c) = b.get(i) {
        if c == b'\\' && q == b'"' {
            i += 2;
        } else if c == q {
            if !multi {
                return i + 1;
            }
            if b.get(i + 1) == Some(&q) && b.get(i + 2) == Some(&q) {
                // Up to two more quotes belong to the string (`""""x"""""`)
                let mut end = i + 3;
                while end < i + 5 && b.get(end) == Some(&q) {
                    end += 1;
                }
                return end;
            }
            i += 1;
        } else if c == b'\n' && !multi {
            return i;
        } else {
            i += 1;
        }
    }
    src.len()
}

/// The text of a key: bare when it can be, else a basic string.
pub fn key_text(name: &str) -> String {
    if !name.is_empty()
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        name.to_string()
    } else {
        json_string(name)
    }
}

/// The lines of the entry `k` of `t` as [`entry_lines`] finds them, or, with `dotted`, also of
/// a dotted key of one value on its line (`version.workspace = true`).
fn lines_of(src: &str, t: &Table, k: &str, dotted: bool) -> Option<Range<usize>> {
    let key = t.key_range(k)?;
    let item = t.get(k)?;
    if let Some(lines) = entry_lines(src, key.clone(), item.offset) {
        return Some(lines);
    }
    let Value::Table(inner) = &item.value else {
        return None;
    };
    let mut entries = inner.iter();
    let ((sub, sub_item), None) = (entries.next()?, entries.next()) else {
        return None;
    };
    if !dotted || matches!(sub_item.value, Value::Table(_)) {
        return None;
    }
    let sub_key = inner.key_range(sub)?;
    let between = src.get(key.end..sub_key.start)?;
    if between.trim_matches([' ', '\t']) != "." {
        return None;
    }
    // The line of `key = value`, read from the start of the dotted key
    entry_lines(src, key.start..sub_key.end, sub_item.offset)
}

/// The line of each entry of the table `t` written under a header, or the error for the first
/// entry written in another form (`dotted`: see [`lines_of`]).
fn table_lines(
    src: &str,
    t: &Table,
    what: &str,
    dotted: bool,
) -> Result<Vec<(String, Range<usize>)>, EditError> {
    t.iter()
        .map(|(k, _)| {
            let key = t.key_range(k).expect("the key was taken from the table");
            lines_of(src, t, k, dotted)
                .map(|lines| (k.to_string(), lines))
                .ok_or_else(|| EditError {
                    range: key,
                    message: format!(
                        "`{k}` in {what} is not written as `key = value` on a line of its own"
                    ),
                })
        })
        .collect()
}

/// Checks that the table `name` of `root` was made by a `[name]` header, and gives the end of
/// that header's line.
fn header_end(src: &str, root: &Table, name: &str) -> Result<usize, EditError> {
    let key = root.key_range(name).expect("the table is in the root");
    let start = src[..key.start].rfind('\n').map_or(0, |i| i + 1);
    let before = src[start..key.start].trim_matches([' ', '\t']);
    let after = src[key.end..].trim_start_matches([' ', '\t']);
    if before != "[" || !after.starts_with(']') {
        return Err(EditError {
            range: key,
            message: format!("`{name}` is not written as a `[{name}]` table"),
        });
    }
    Ok(line_end(src, key.end))
}

/// `src` with the dependency `name` set to `value` (a TOML value as text) in `[dependencies]`:
/// its line replaced when it is there, else a line added after the last one (or a
/// `[dependencies]` table added at the end).
pub fn set_dependency(src: &str, name: &str, value: &str) -> Result<String, EditError> {
    set_in(src, "dependencies", name, value, false)
}

/// `src` with the key `key` of the table `table` (a table of the root written under a `[table]`
/// header) set to `value` (a TOML value as text), as [`set_dependency`] does in
/// `[dependencies]`; the line replaced may also be a dotted key of one value
/// (`version.workspace = true`). `puy publish` rewrites the values a member takes from its
/// workspace with it (`docs/spec/packages.md` 8.3).
pub fn set_entry(src: &str, table: &str, key: &str, value: &str) -> Result<String, EditError> {
    set_in(src, table, key, value, true)
}

fn set_in(
    src: &str,
    table: &str,
    name: &str,
    value: &str,
    dotted: bool,
) -> Result<String, EditError> {
    let root = puy_toml::parse(src).map_err(|e| EditError {
        range: e.offset..e.offset,
        message: e.message,
    })?;
    let line = format!("{} = {value}\n", key_text(name));
    let Some(item) = root.get(table) else {
        let mut out = src.to_string();
        if !out.is_empty() && !out.ends_with('\n') {
            out.push('\n');
        }
        if !out.is_empty() && !out.ends_with("\n\n") {
            out.push('\n');
        }
        out.push_str(&format!("[{table}]\n"));
        out.push_str(&line);
        return Ok(out);
    };
    let Value::Table(t) = &item.value else {
        return Err(EditError {
            range: root.key_range(table).expect("in the root"),
            message: format!("`{table}` is not a table"),
        });
    };
    let header = header_end(src, &root, table)?;
    let lines = table_lines(src, t, &format!("`[{table}]`"), dotted)?;
    let (at, replace) = match lines.iter().find(|(k, _)| k == name) {
        Some((_, r)) => (r.start, r.end),
        None => {
            let at = lines.last().map_or(header, |(_, r)| r.end);
            (at, at)
        }
    };
    let mut out = String::with_capacity(src.len() + line.len() + 1);
    out.push_str(&src[..at]);
    if !out.is_empty() && !out.ends_with('\n') {
        out.push('\n');
    }
    out.push_str(&line);
    out.push_str(&src[replace..]);
    Ok(out)
}

/// `src` without the dependency `name` (`Ok(None)` when `[dependencies]` does not have it).
pub fn remove_dependency(src: &str, name: &str) -> Result<Option<String>, EditError> {
    let root = puy_toml::parse(src).map_err(|e| EditError {
        range: e.offset..e.offset,
        message: e.message,
    })?;
    let Some(Value::Table(t)) = root.get("dependencies").map(|i| &i.value) else {
        return Ok(None);
    };
    let Some(item) = t.get(name) else {
        return Ok(None);
    };
    let key = t.key_range(name).expect("the key is in the table");
    let lines = entry_lines(src, key.clone(), item.offset).ok_or_else(|| EditError {
        range: key,
        message: format!(
            "`{name}` in `[dependencies]` is not written as `key = value` on a line of its own"
        ),
    })?;
    // A dependency of a table written inline (`dependencies = { … }`) has no line of its own:
    // its line is the root's key
    header_end(src, &root, "dependencies")?;
    Ok(Some(format!(
        "{}{}",
        &src[..lines.start],
        &src[lines.end..]
    )))
}

/// `src` without the lines of the keys `keys` of its root table (`puy init --from` moves
/// `toolchain` and `edition` of inline metadata to `[package]`).
pub fn remove_root_keys(src: &str, keys: &[&str]) -> Result<String, EditError> {
    let root = puy_toml::parse(src).map_err(|e| EditError {
        range: e.offset..e.offset,
        message: e.message,
    })?;
    let mut cut: Vec<Range<usize>> = Vec::new();
    for k in keys {
        if let Some(item) = root.get(k) {
            let key = root.key_range(k).expect("the key is in the root");
            cut.push(
                entry_lines(src, key.clone(), item.offset).ok_or_else(|| EditError {
                    range: key,
                    message: format!("`{k}` is not written as `key = value` on a line of its own"),
                })?,
            );
        }
    }
    cut.sort_by_key(|r| r.start);
    let mut out = String::new();
    let mut at = 0;
    for r in cut {
        out.push_str(&src[at..r.start]);
        at = r.end;
    }
    out.push_str(&src[at..]);
    Ok(out)
}

/// Rewrites just the string values of `path` in inline dependency tables.
pub fn rewrite_dependency_paths(
    src: &str,
    mut rewrite: impl FnMut(&str) -> Result<Option<String>, String>,
) -> Result<String, EditError> {
    let root = puy_toml::parse(src).map_err(|e| EditError {
        range: e.offset..e.offset,
        message: e.message,
    })?;
    let Some(Value::Table(deps)) = root.get("dependencies").map(|i| &i.value) else {
        return Ok(src.to_owned());
    };
    let mut out = String::with_capacity(src.len());
    let mut at = 0;
    for (_, item) in deps.iter() {
        let Value::Table(dep) = &item.value else {
            continue;
        };
        if src.as_bytes().get(item.offset) != Some(&b'{') {
            continue;
        }
        let Some(Item {
            value: Value::String(path),
            offset,
        }) = dep.get("path")
        else {
            continue;
        };
        let rewritten = rewrite(path).map_err(|message| EditError {
            range: *offset..string_end(src, *offset),
            message,
        })?;
        if let Some(path) = rewritten {
            out.push_str(&src[at..*offset]);
            // TOML basic strings share JSON escapes and also require that DEL be escaped.
            out.push_str(&json_string(&path).replace('\u{7f}', "\\u007f"));
            at = string_end(src, *offset);
        }
    }
    out.push_str(&src[at..]);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::{remove_dependency, remove_root_keys, set_dependency, set_entry};

    // A new dependency goes after the last one; comments and blank lines stay where they are.
    #[test]
    fn added_after_the_last_dependency() {
        let src = "[package]\nname = \"a\"\n\n[dependencies]\n# json\n\"@acme/json\" = \"^1.0\" # pinned\n\n[warnings]\n";
        let out = set_dependency(src, "@acme/log", "\"^2.1\"").expect("editable");
        assert_eq!(
            out,
            "[package]\nname = \"a\"\n\n[dependencies]\n# json\n\"@acme/json\" = \"^1.0\" # pinned\n\"@acme/log\" = \"^2.1\"\n\n[warnings]\n"
        );
    }

    // A dependency that is there has its line replaced, and only that line.
    #[test]
    fn replaced_in_place() {
        let src = "[dependencies]\nzeta = \"1\"\n\"@acme/json\" = { version = \"^1.0\", source = \"team\" }\nalpha = \"2\"\n";
        let out = set_dependency(src, "@acme/json", "\"^1.4\"").expect("editable");
        assert_eq!(
            out,
            "[dependencies]\nzeta = \"1\"\n\"@acme/json\" = \"^1.4\"\nalpha = \"2\"\n"
        );
    }

    // Without `[dependencies]`, the table is added at the end after a blank line.
    #[test]
    fn table_added_at_the_end() {
        for (src, expected) in [
            (
                "[package]\nname = \"a\"",
                "[package]\nname = \"a\"\n\n[dependencies]\nb = \"^1.0\"\n",
            ),
            (
                "[package]\nname = \"a\"\n\n",
                "[package]\nname = \"a\"\n\n[dependencies]\nb = \"^1.0\"\n",
            ),
            ("[dependencies]", "[dependencies]\nb = \"^1.0\"\n"),
        ] {
            assert_eq!(
                set_dependency(src, "b", "\"^1.0\"").as_deref(),
                Ok(expected),
                "{src:?}"
            );
        }
    }

    // Forms that are not one line per dependency are refused at the key to edit by hand.
    #[test]
    fn other_forms_are_refused() {
        for (src, at) in [
            ("dependencies = { a = \"1\" }\n", 0),
            ("[dependencies]\na.version = \"1\"\n", 15),
            ("[dependencies.a]\nversion = \"1\"\n", 1),
        ] {
            let e = set_dependency(src, "b", "\"1\"").expect_err("not editable");
            assert_eq!(e.range.start, at, "{src:?}: {}", e.message);
        }
    }

    // `set_entry` also replaces a dotted key of one value on its line; `set_dependency` does
    // not (`puy add` refuses dotted keys).
    #[test]
    fn dotted_key_replaced_by_set_entry() {
        let src =
            "[package]\nname = \"a\"\nversion . workspace = true # shared\nedition = \"2027\"\n";
        assert_eq!(
            set_entry(src, "package", "version", "\"0.3.0\"").as_deref(),
            Ok("[package]\nname = \"a\"\nversion = \"0.3.0\"\nedition = \"2027\"\n")
        );
        let deps = "[dependencies]\nb.workspace = true\n";
        assert!(set_dependency(deps, "b", "\"^1.0\"").is_err());
        assert_eq!(
            set_entry(deps, "dependencies", "b", "\"^1.0\"").as_deref(),
            Ok("[dependencies]\nb = \"^1.0\"\n")
        );
    }

    // A removed dependency takes its whole line, a value over several lines included.
    #[test]
    fn removed_with_its_lines() {
        let src = "[dependencies]\na = \"1\"\nb = '''\n1'''  # x\nc = \"3\"\n";
        assert_eq!(
            remove_dependency(src, "b").expect("editable").as_deref(),
            Some("[dependencies]\na = \"1\"\nc = \"3\"\n")
        );
        assert_eq!(remove_dependency(src, "d").expect("editable"), None);
        assert!(remove_dependency("dependencies = { a = \"1\" }\n", "a").is_err());
    }

    // The keys of the root are taken out with their lines; the rest stays.
    #[test]
    fn root_keys_removed() {
        let src = "toolchain = \"0.1.0\"\n# settings\nedition = \"2027\"\n[runtime]\nlog-level = \"info\"\n";
        assert_eq!(
            remove_root_keys(src, &["toolchain", "edition"]).expect("editable"),
            "# settings\n[runtime]\nlog-level = \"info\"\n"
        );
    }
}
