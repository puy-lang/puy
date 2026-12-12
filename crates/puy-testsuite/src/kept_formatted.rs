//! The sources kept formatted (`docs/design/formatter.md` 8.4): the standard library (its unit
//! files and the fragments they include) and `examples/`. The test
//! `stdlib_and_examples_are_formatted` checks them, and the program `fmt-stdlib` formats them in
//! place; both format a file with [`format_kept`].

use puy_fmt::{FormatOptions, Fragment, check_meaning, format};

/// The directory of the units of the standard library, from the root of the repository.
pub const STDLIB_UNITS: &str = "crates/puy-stdlib/units";

/// Whether the file at `path` (from the root of the repository, with `/`) is kept formatted.
pub fn is_kept(path: &str) -> bool {
    (path.starts_with("examples/") && path.ends_with(".pas"))
        || (path.starts_with(STDLIB_UNITS) && (path.ends_with(".pas") || path.ends_with(".inc")))
}

/// The formatted text of the source `text` of the file at `path` (an `.inc` of the standard
/// library read as the fragment its name gives), or why it is not formatted: refused, or a text
/// that changes the program.
pub fn format_kept(path: &str, text: &[u8]) -> Result<String, String> {
    let fragment = if path.ends_with(".inc") {
        Some(Fragment::of_path(path).ok_or_else(|| {
            format!("{path}: not a fragment the formatter reads (`Name.Interface.inc`, ...)")
        })?)
    } else {
        None
    };
    let options = FormatOptions {
        fragment,
        ..FormatOptions::default()
    };
    let outcome = format(text, &options);
    let Some(formatted) = outcome.text.as_deref() else {
        let errors: Vec<String> = outcome
            .diagnostics
            .iter()
            .map(|d| match d.code {
                Some(code) => format!("{code}: {}", d.message),
                None => d.message.clone(),
            })
            .collect();
        return Err(format!("{path}: refused: {}", errors.join("; ")));
    };
    check_meaning(text, &outcome)
        .map_err(|e| format!("{path}: formatting changed the program: {}", e.detail))?;
    Ok(formatted.to_string())
}

/// The first lines where `old` and `new` differ, for the messages: the line number and a few
/// lines of each.
pub fn first_difference(old: &str, new: &str) -> String {
    let a: Vec<&str> = old.lines().collect();
    let b: Vec<&str> = new.lines().collect();
    let at = (0..a.len().max(b.len()))
        .find(|&i| a.get(i) != b.get(i))
        .unwrap_or(0);
    let show = |lines: &[&str]| {
        lines
            .iter()
            .skip(at)
            .take(4)
            .map(|l| format!("    {l}\n"))
            .collect::<String>()
    };
    format!(
        "  line {}:\n  now:\n{}  formatted:\n{}",
        at + 1,
        show(&a),
        show(&b)
    )
}
