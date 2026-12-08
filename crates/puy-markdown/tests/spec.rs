//! Runs the examples of the CommonMark and GFM specifications against puy-markdown.
//!
//! The examples are not in the repository (they are CC-BY-SA 4.0; docs/design/apps.md 3.7):
//! `scripts/markdown-spec.py` downloads the pinned CommonMark `spec.json` and GFM `spec.txt`,
//! checks their hashes and runs this test with their paths in `PUY_MARKDOWN_COMMONMARK_SPEC`
//! and `PUY_MARKDOWN_GFM_SPEC`. Without a variable its test does nothing. The examples that
//! are known to fail are listed with a reason in `tests/spec-skip/`; a listed example that
//! passes is an error too.

use std::collections::BTreeSet;

use puy_markdown::{Options, to_html};

/// Reads the example numbers of a skip list (`<number> # reason` per line).
fn skip_list(text: &str) -> BTreeSet<u64> {
    text.lines()
        .map(|line| line.split('#').next().unwrap_or("").trim())
        .filter(|line| !line.is_empty())
        .map(|number| {
            number
                .parse()
                .unwrap_or_else(|_| panic!("bad example number {number:?} in the skip list"))
        })
        .collect()
}

/// An example of a specification.
struct Example {
    number: u64,
    section: String,
    markdown: String,
    html: String,
    /// The GFM extensions the example is for (`table`, `autolink` and so on; `disabled` for
    /// the ones the specification does not run). Empty for the CommonMark examples.
    extensions: Vec<String>,
}

/// Reads the examples of the CommonMark `spec.json`.
fn json_examples(text: &str) -> Vec<Example> {
    let examples: Vec<serde_json::Value> =
        serde_json::from_str(text).expect("the specification examples are JSON");
    examples
        .iter()
        .map(|example| Example {
            number: example["example"]
                .as_u64()
                .expect("each example has a number"),
            section: example["section"].as_str().unwrap_or("").to_string(),
            markdown: example["markdown"]
                .as_str()
                .expect("each example has markdown")
                .to_string(),
            html: example["html"]
                .as_str()
                .expect("each example has html")
                .to_string(),
            extensions: Vec::new(),
        })
        .collect()
}

/// Reads the examples of a `spec.txt`: each is a block that opens with a fence of 32
/// backticks and the word `example` (and the names of its extensions), holds the Markdown,
/// a line `.` and the HTML, and closes with the fence. `→` stands for a tab. The examples
/// are numbered from 1 in order, the disabled ones included.
fn text_examples(text: &str) -> Vec<Example> {
    const FENCE: &str = "````````````````````````````````";
    let mut examples = Vec::new();
    let mut section = String::new();
    let mut lines = text.lines();
    while let Some(line) = lines.next() {
        if let Some(rest) = line.strip_prefix(FENCE) {
            let mut words = rest.split_whitespace();
            if words.next() != Some("example") {
                continue;
            }
            let extensions = words.map(str::to_string).collect();
            let (mut markdown, mut html) = (String::new(), String::new());
            let mut in_html = false;
            for line in lines.by_ref() {
                if line == FENCE {
                    break;
                }
                if line == "." && !in_html {
                    in_html = true;
                    continue;
                }
                let target = if in_html { &mut html } else { &mut markdown };
                target.push_str(&line.replace('\u{2192}', "\t"));
                target.push('\n');
            }
            examples.push(Example {
                number: examples.len() as u64 + 1,
                section: section.clone(),
                markdown,
                html,
                extensions,
            });
        } else if let Some(heading) = line.strip_prefix("## ").or(line.strip_prefix("# ")) {
            section = heading.to_string();
        }
    }
    examples
}

fn run_examples(examples: &[Example], skip: &str, options_for: impl Fn(&Example) -> Options) {
    let skip = skip_list(skip);
    let mut failed = Vec::new();
    let mut unexpectedly_passed = Vec::new();
    for example in examples {
        let number = example.number;
        let actual = to_html(&example.markdown, &options_for(example));
        let passed = actual == example.html;
        if passed && skip.contains(&number) {
            unexpectedly_passed.push(number);
        } else if !passed && !skip.contains(&number) {
            eprintln!(
                "example {number} ({}):\n--- markdown\n{}--- expected\n{}--- actual\n{actual}",
                example.section, example.markdown, example.html
            );
            failed.push(number);
        }
    }
    eprintln!(
        "{} examples, {} failed, {} skipped, {} listed as failing but passed",
        examples.len(),
        failed.len(),
        skip.len(),
        unexpectedly_passed.len()
    );
    assert!(failed.is_empty(), "failed examples: {failed:?}");
    assert!(
        unexpectedly_passed.is_empty(),
        "examples listed as failing that pass: {unexpectedly_passed:?}"
    );
}

/// The text of the specification file named by `variable`, if it is set.
fn spec_file(variable: &str) -> Option<String> {
    let Ok(path) = std::env::var(variable) else {
        eprintln!(
            "{variable} is not set; run scripts/markdown-spec.py to run the specification examples"
        );
        return None;
    };
    Some(std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("cannot read {path}: {e}")))
}

// The CommonMark examples, read without the GFM extensions, show raw HTML and every URL as
// written.
#[test]
fn commonmark_examples() {
    let Some(text) = spec_file("PUY_MARKDOWN_COMMONMARK_SPEC") else {
        return;
    };
    let options = Options {
        allow_raw_html: true,
        allow_unsafe_urls: true,
        gfm: false,
        ..Options::default()
    };
    run_examples(
        &json_examples(&text),
        include_str!("spec-skip/commonmark-0.31.2.txt"),
        |_| options.clone(),
    );
}

// The GFM examples: those of an extension with the GFM extensions, the others (the CommonMark
// part, as the specification runs them) without. Raw HTML and every URL are shown as written.
#[test]
fn gfm_examples() {
    let Some(text) = spec_file("PUY_MARKDOWN_GFM_SPEC") else {
        return;
    };
    let examples = text_examples(&text);
    assert!(
        examples
            .iter()
            .any(|example| !example.extensions.is_empty()),
        "the GFM specification has examples of the extensions"
    );
    run_examples(
        &examples,
        include_str!("spec-skip/gfm-0.29.txt"),
        |example| Options {
            allow_raw_html: true,
            allow_unsafe_urls: true,
            gfm: !example.extensions.is_empty(),
            ..Options::default()
        },
    );
}
