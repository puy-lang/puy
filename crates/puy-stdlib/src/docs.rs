//! Taking the documentation comments (`///`) out of the sources and putting them back, shared by
//! the build (`build.rs`, which includes this file) and this crate.
//!
//! The compiler reads the sources without the comments, which only `puy doc` shows: they are
//! embedded apart from the sources (`docs/spec/doc-comments.md` 4.7).

/// The source with an empty line in place of each documentation comment of its interface, so that
/// the line numbers stay, and those comments with an empty line in place of every other line.
///
/// The interface ends at the line `implementation`; `puy doc` reads nothing after it. An included
/// file has no such line, so the comments of one for the implementation are taken out too. The
/// text is not parsed: a line of a multi-line string must not start with `///`.
#[cfg_attr(not(test), allow(dead_code))] // called by the build
pub fn split(source: &str) -> (String, String) {
    let mut code = String::with_capacity(source.len());
    let mut docs = String::new();
    let mut in_interface = true;
    for line in source.split_inclusive('\n') {
        let text = line.trim();
        in_interface &= !text.eq_ignore_ascii_case("implementation");
        let (with_text, empty) = if in_interface && is_doc(text) {
            (&mut docs, &mut code)
        } else {
            (&mut code, &mut docs)
        };
        with_text.push_str(line);
        empty.push('\n');
    }
    // Most files have few comments, and those at the start
    let len = docs.trim_end_matches('\n').len();
    docs.truncate((len + 1).min(docs.len()));
    if len == 0 {
        docs.clear();
    }
    (code, docs)
}

/// A line that holds only a `DOC_COMMENT` (`docs/spec/lexical.md` 2): `////` starts an ordinary
/// comment.
fn is_doc(line: &str) -> bool {
    line.starts_with("///") && !line.starts_with("////")
}

/// The source that [`split`] made `code` and `docs` from.
#[allow(dead_code)] // not called by the build
pub fn join(code: &str, docs: &str) -> String {
    let mut out = String::with_capacity(code.len() + docs.len());
    let mut docs = docs.split_inclusive('\n');
    for line in code.split_inclusive('\n') {
        match docs.next() {
            Some(doc) if doc != "\n" => {
                // `split` left an empty line where it took the comment out
                debug_assert!(line.trim().is_empty(), "a comment over code: {line:?}");
                out.push_str(doc);
            }
            _ => out.push_str(line),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{join, split};

    // The lines keep their numbers in both texts, and what the compiler reads has no comment of
    // the interface; ordinary comments and those of the implementation stay.
    #[test]
    fn comments_leave_empty_lines() {
        let source = "unit U;\n\ninterface\n\n/// Adds.\n//// Not a comment to show.\n\
                      procedure P;\n\nimplementation\n\n/// Kept.\nend.\n";
        let (code, docs) = split(source);
        assert_eq!(
            code,
            "unit U;\n\ninterface\n\n\n//// Not a comment to show.\n\
             procedure P;\n\nimplementation\n\n/// Kept.\nend.\n"
        );
        assert_eq!(docs, "\n\n\n\n/// Adds.\n");
        assert_eq!(join(&code, &docs), source);
    }

    // A file without documentation comments takes no room in the documentation.
    #[test]
    fn no_comments_make_no_docs() {
        let source = "const\n  A = 1; // One\n";
        assert_eq!(split(source), (source.to_string(), String::new()));
        assert_eq!(join(source, ""), source);
    }

    // Comments that belong to another text must not replace its code silently.
    #[test]
    #[cfg(debug_assertions)]
    #[should_panic(expected = "a comment over code")]
    fn comments_do_not_replace_code() {
        join("procedure P;\n", "/// Adds.\n");
    }
}
