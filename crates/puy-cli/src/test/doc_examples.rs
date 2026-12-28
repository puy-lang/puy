//! Finds the examples in the documentation comments of a package (`docs/spec/doc-comments.md` 8).

use std::collections::HashMap;

use puy_core::doc::comment::{CodeBlock, Comment};
use puy_core::doc::{self, Decl, Reader};
use puy_core::driver::{PackageRoot, is_unit_source, unit_name_of};
use puy_core::source::{SourceMap, SourceProvider};

use super::cannot_read_diagnostic;
use super::examples::{Chosen, Example, example_name, is_example};
use crate::args::TestArgs;

/// The examples of the units under `src/` of the package at `prefix` that `args` name (all of
/// them without paths), in the order of the units' names and of the declarations. The errors of
/// the units that cannot be read are kept in the [`Reader`].
pub(super) fn find(
    args: &TestArgs,
    root: &PackageRoot,
    prefix: &str,
    defines: &[String],
    provider: &mut dyn SourceProvider,
) -> (Vec<Example>, Reader) {
    let mut reader = Reader::new(defines.to_vec());
    let chosen = Chosen::new(args, root);
    let mut units: Vec<(String, String)> = provider
        .list(&format!("{prefix}src"))
        .unwrap_or_default()
        .into_iter()
        .map(|f| format!("src/{}", f.replace('\\', "/")))
        .filter(|rel| chosen.has(rel))
        .filter_map(|rel| Some((unit_name_of(rel.strip_prefix("src/")?)?, rel)))
        .collect();
    units.sort_by_cached_key(|(name, rel)| (name.to_ascii_lowercase(), rel.clone()));
    let mut out = Vec::new();
    for (name, rel) in units {
        let path = format!("{prefix}{rel}");
        let bytes = match provider.read(&path) {
            Ok(bytes) => bytes,
            Err(e) => {
                reader.errors.push(cannot_read_diagnostic(&path, &e));
                continue;
            }
        };
        if !may_have_examples(&bytes) || !is_unit_source(&bytes) {
            continue;
        }
        let include_root = Some(prefix.to_string());
        if let Some(unit) = reader.read(&path, bytes, include_root, provider) {
            Finder {
                unit: &name,
                prefix,
                sources: &reader.sources,
                numbers: HashMap::new(),
                out: &mut out,
            }
            .unit(&unit);
        }
    }
    (out, reader)
}

/// Whether a unit is worth parsing: it has a documentation comment and a code fence.
fn may_have_examples(bytes: &[u8]) -> bool {
    let has = |text: &[u8]| bytes.windows(text.len()).any(|w| w == text);
    has(b"///") && (has(b"```") || has(b"~~~"))
}

struct Finder<'a> {
    unit: &'a str,
    prefix: &'a str,
    sources: &'a SourceMap,
    /// How many code blocks the declarations of a name (in lowercase) have had.
    numbers: HashMap<String, u32>,
    out: &'a mut Vec<Example>,
}

impl Finder<'_> {
    fn unit(&mut self, unit: &doc::Unit) {
        self.comment(unit.doc.as_ref(), self.unit);
        for d in &unit.decls {
            self.decl(d, self.unit);
        }
    }

    fn decl(&mut self, d: &Decl, parent: &str) {
        // A comment on several names (`A, B: Integer`) is one of the first
        let name = d.names.first().map_or("", String::as_str);
        let path = format!("{parent}.{name}");
        self.comment(d.doc.as_ref(), &path);
        for m in &d.members {
            self.decl(m, &path);
        }
    }

    fn comment(&mut self, comment: Option<&doc::Comment>, path: &str) {
        let Some(comment) = comment else { return };
        for block in Comment::parse(comment).code_blocks {
            if !is_example(&block) {
                continue;
            }
            let number = self.numbers.entry(path.to_ascii_lowercase()).or_default();
            *number += 1;
            let name = example_name(path, *number);
            self.out.extend(self.example(name, &block));
        }
    }

    fn example(&self, name: String, block: &CodeBlock) -> Option<Example> {
        Example::of_block(
            name,
            self.unit.to_string(),
            block,
            self.sources,
            self.prefix,
            vec!["System.SysUtils".to_string(), self.unit.to_string()],
        )
    }
}
