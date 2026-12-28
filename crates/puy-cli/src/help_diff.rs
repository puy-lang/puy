//! `puy help diff` (`docs/spec/doc-comments.md` 6): a summary of the differences from Delphi.

/// The summary. `tests/cli/help_diff.rs` runs its examples.
const DIFFERENCES: &str = include_str!("help_diff.md");

/// Shows the differences, or the sections whose heading has every word of `words`.
pub fn run(words: &[String]) -> u8 {
    // A checkout on Windows may have CRLF
    let text = DIFFERENCES.replace("\r\n", "\n");
    if words.is_empty() {
        crate::output::write_stdout(&text);
        return 0;
    }
    let found = sections(&text, words);
    if found.is_empty() {
        let words: Vec<String> = words.iter().map(|w| format!("`{w}`")).collect();
        eprintln!(
            "error: no heading of the differences from Delphi has {}",
            words.join(" and ")
        );
        return 2;
    }
    crate::output::write_stdout(&found);
    0
}

/// The sections of `text` whose heading has every word (ignoring case), each up to the next
/// heading of its level or above. A section inside another one found is part of it.
fn sections(text: &str, words: &[String]) -> String {
    let words: Vec<String> = words.iter().map(|w| w.to_lowercase()).collect();
    let mut out = String::new();
    // The level of the section being copied
    let mut copying: Option<usize> = None;
    let mut in_code = false;
    for line in text.lines() {
        if line.trim_start().starts_with("```") {
            in_code = !in_code;
        }
        let level = line.bytes().take_while(|&b| b == b'#').count();
        if !in_code && level > 0 && line[level..].starts_with(' ') {
            if copying.is_some_and(|c| level <= c) {
                copying = None;
            }
            let title = line.to_lowercase();
            // The title of the document names no section
            if copying.is_none() && level > 1 && words.iter().all(|w| title.contains(w)) {
                copying = Some(level);
            }
        }
        if copying.is_some() {
            out.push_str(line);
            out.push('\n');
        }
    }
    let shown = out.trim_end().len();
    out.truncate(shown);
    if !out.is_empty() {
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::sections;

    // A section goes up to the next heading of its level or above, with the headings below it; a
    // `#` in a code block is no heading.
    #[test]
    fn sections_by_words() {
        let text = "# Title goto\n\n## Goto and label\n\na\n\n### goto\n\n```\n## goto x\n```\n\n## With\n\nb\n\n### Label goto\n\nc\n";
        let find = |words: &[&str]| {
            sections(
                text,
                &words.iter().map(|w| w.to_string()).collect::<Vec<_>>(),
            )
        };
        assert_eq!(
            find(&["GOTO", "label"]),
            "## Goto and label\n\na\n\n### goto\n\n```\n## goto x\n```\n\n### Label goto\n\nc\n"
        );
        assert_eq!(find(&["with"]), "## With\n\nb\n\n### Label goto\n\nc\n");
        assert_eq!(find(&["x"]), "");
    }
}
