//! Reading the words of the standard library sources, shared by the build (`build.rs`, which
//! includes this file) and the tests of this crate.

/// The identifiers of a Pascal source with the byte offsets of their starts, in order. Not those
/// in comments, directives and strings; words that are keywords are included.
pub fn identifiers(text: &str) -> impl Iterator<Item = (usize, &str)> {
    let b = text.as_bytes();
    let mut i = 0;
    std::iter::from_fn(move || {
        while i < b.len() {
            let c = b[i];
            if c == b'/' && b.get(i + 1) == Some(&b'/') {
                while i < b.len() && b[i] != b'\n' {
                    i += 1;
                }
            } else if c == b'{' {
                while i < b.len() && b[i] != b'}' {
                    i += 1;
                }
                i += 1;
            } else if c == b'(' && b.get(i + 1) == Some(&b'*') {
                i += 2;
                while i + 1 < b.len() && !(b[i] == b'*' && b[i + 1] == b')') {
                    i += 1;
                }
                i += 2;
            } else if c == b'\'' {
                i += 1;
                while i < b.len() && b[i] != b'\'' {
                    i += 1;
                }
                i += 1;
            } else if c.is_ascii_alphabetic() || c == b'_' {
                let start = i;
                while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'_') {
                    i += 1;
                }
                return Some((start, &text[start..i]));
            } else if c.is_ascii_digit() || c == b'$' || c == b'#' {
                // A number (`$FF`, `1e5`) or a character (`#$0A`): not an identifier
                i += 1;
                while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'$') {
                    i += 1;
                }
            } else {
                i += 1;
            }
        }
        None
    })
}

/// The line (from 1) of the first `uses` clause of a source, if it has one: the keyword `uses`
/// outside comments, directives and strings (not the escaped identifier `&uses`).
pub fn uses_line(text: &str) -> Option<usize> {
    identifiers(text)
        .find(|&(at, word)| word.eq_ignore_ascii_case("uses") && !text[..at].ends_with('&'))
        .map(|(at, _)| text[..at].matches('\n').count() + 1)
}

#[cfg(test)]
mod tests {
    use super::uses_line;

    // A `uses` clause in an included file is a build error (docs/spec/collections.md 1.2), so
    // the check must find it and report its line.
    #[test]
    fn uses_clause_is_found_with_its_line() {
        let text = "// Helpers\n\nuses System.Native;\n\nprocedure P;\nbegin\nend;\n";
        assert_eq!(uses_line(text), Some(3));
        assert_eq!(uses_line("USES System.Math;\n"), Some(1));
    }

    // The word `uses` in comments, directives and strings, and the escaped identifier `&uses`,
    // is not a clause: the sources mention it in comments.
    #[test]
    fn uses_outside_code_is_not_a_clause() {
        for (idx, text) in [
            "// not used here to keep the uses short\n",
            "{ uses System.Native; }\n",
            "(* uses System.Native; *)\n",
            "{$IFDEF X} {uses} {$ENDIF}\n",
            "const S = 'uses System.Native;';\n",
            "var &uses: Integer;\n",
            "procedure UsesNothing;\nbegin\nend;\n",
        ]
        .iter()
        .enumerate()
        {
            assert_eq!(uses_line(text), None, "{idx}: {text}");
        }
    }
}
