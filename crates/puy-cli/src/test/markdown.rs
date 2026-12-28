//! Finds the examples in the Markdown files that `markdown` of `[test]` in `puy.toml` names
//! (`docs/spec/doc-comments.md` 9).

use std::collections::{BTreeSet, HashMap};
use std::path::Path;

use puy_core::diagnostics::{Code, Diagnostic, Severity, Stage};
use puy_core::doc::Reader;
use puy_core::doc::comment::Comment;
use puy_core::driver::PackageRoot;
use puy_core::source::{SourceFile, SourceProvider};

use super::examples::{Chosen, Example, example_name, is_example};
use super::{cannot_read_diagnostic, walk_package};
use crate::args::TestArgs;
use crate::manifest::ResourceGlob;

/// Whether the name of a file is that of a Markdown file.
pub(super) fn is_markdown(path: &str) -> bool {
    let ext = Path::new(path).extension().and_then(|e| e.to_str());
    ext.is_some_and(|e| e.eq_ignore_ascii_case("md") || e.eq_ignore_ascii_case("markdown"))
}

/// The Markdown files of the package at `prefix` that `globs` name, from its root and in the
/// order of their paths, and an error for each pattern that names none.
pub(super) fn files(globs: &[ResourceGlob], prefix: &str) -> (BTreeSet<String>, Vec<Diagnostic>) {
    let mut out = BTreeSet::new();
    let mut errors = Vec::new();
    for glob in globs {
        let before =
            |f: &String| is_markdown(f) && crate::glob::names_with(&glob.pattern, f, false);
        let mut found = under(&glob.pattern, prefix);
        found.retain(before);
        if found.is_empty() {
            let message = format!(
                "the pattern `{}` of `test.markdown` names no Markdown file (`*.md`, `*.markdown`)",
                glob.pattern
            );
            errors.push(
                Diagnostic::new(Code::E(2513), Severity::Error, message, Stage::Driver)
                    .with_primary(glob.span, ""),
            );
        }
        out.extend(found);
    }
    (out, errors)
}

/// The files under the place that the fixed parts of `pattern` (before one with `*` or `?`) name,
/// or that file. No symbolic link is followed.
fn under(pattern: &str, prefix: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rel = String::new();
    let mut parts = pattern.trim_end_matches('/').split('/').peekable();
    while let Some(part) = parts.next_if(|p| !p.contains(['*', '?'])) {
        // Looked up in its folder: the name is as written there even where the file system does not
        // tell upper case from lower case
        let folder = match format!("{prefix}{rel}") {
            folder if folder.is_empty() => ".".to_string(),
            folder => folder,
        };
        let entries = std::fs::read_dir(folder).into_iter().flatten().flatten();
        let kind = entries
            .filter(|e| e.file_name() == part)
            .find_map(|e| e.file_type().ok());
        rel.push_str(part);
        match kind {
            Some(kind) if kind.is_dir() => rel.push('/'),
            Some(kind) if kind.is_file() && parts.peek().is_none() => {
                out.push(rel);
                return out;
            }
            _ => return out,
        }
    }
    // The names that start with `.` are walked only for a pattern that writes one
    let hidden = parts.any(|p| p.starts_with('.'));
    let skip = |dir: &str| dir == "dist" || (!hidden && is_hidden(dir));
    walk_package(prefix, &rel, &skip, &mut |f| out.push(f));
    out
}

fn is_hidden(path: &str) -> bool {
    path.rsplit('/').next().is_some_and(|n| n.starts_with('.'))
}

/// The examples of those of `files` that `args` name, in the order of the files and of their
/// lines. The files that cannot be read are errors of `reader`.
pub(super) fn find(
    files: &BTreeSet<String>,
    args: &TestArgs,
    root: &PackageRoot,
    prefix: &str,
    reader: &mut Reader,
    provider: &mut dyn SourceProvider,
) -> Vec<Example> {
    let chosen = Chosen::new(args, root);
    let mut out = Vec::new();
    for rel in files.iter().filter(|f| chosen.has(f)) {
        let path = format!("{prefix}{rel}");
        let bytes = match provider.read(&path) {
            Ok(bytes) => bytes,
            Err(e) => {
                reader.errors.push(cannot_read_diagnostic(&path, &e));
                continue;
            }
        };
        let file = reader.sources.add(SourceFile::new(path, bytes));
        let document = Comment::parse_file(&reader.sources, file);
        // How many examples each heading (in lowercase, as `--exact` compares names) has had
        let mut numbers: HashMap<String, u32> = HashMap::new();
        for block in document.code_blocks.iter().filter(|b| is_example(b)) {
            let under = match document.heading_before(block.place.line as usize - 1) {
                Some(heading) => format!("{rel}: {heading}"),
                None => rel.clone(),
            };
            let number = numbers.entry(under.to_ascii_lowercase()).or_default();
            *number += 1;
            out.extend(Example::of_block(
                example_name(&under, *number),
                rel.clone(),
                block,
                &reader.sources,
                prefix,
                vec!["System.SysUtils".to_string()],
            ));
        }
    }
    out
}
