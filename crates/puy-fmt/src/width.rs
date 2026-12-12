//! The display width of text (`docs/design/formatter.md` 3.6, `docs/spec/fmt.md` 1.3): the line
//! length the printer keeps lines within is counted with it.

use crate::width_tables::WIDTH_RUNS;

/// The width counted for a tab (the same as the expansion in the rendering of diagnostics).
pub const TAB_WIDTH: usize = 4;

/// The display width of a character: 2 for East Asian Width `W` and `F`, 0 for the general
/// categories `Mn` and `Me` and for U+200B..U+200D and U+FEFF, [`TAB_WIDTH`] for a tab, and 1 for
/// the others (the ambiguous `A` included).
pub fn char_width(c: char) -> usize {
    if c == '\t' {
        return TAB_WIDTH;
    }
    let cp = u32::from(c);
    // The run holding `cp` is the last one starting at or before it; the first starts at U+0000
    let run = WIDTH_RUNS.partition_point(|&w| (w >> 2) <= cp) - 1;
    (WIDTH_RUNS[run] & 0b11) as usize
}

/// The display width of a text: the sum of [`char_width`] of its characters.
pub fn str_width(s: &str) -> usize {
    if s.is_ascii() && !s.contains('\t') {
        return s.len();
    }
    s.chars().map(char_width).sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    // Each class of the rule in `docs/spec/fmt.md` 1.3, with a character from it.
    #[test]
    fn widths_of_each_class() {
        let cases = [
            ('a', 1, "ASCII (Na)"),
            ('\u{00A1}', 1, "ambiguous (A)"),
            ('\u{00E9}', 1, "neutral (N)"),
            ('あ', 2, "wide (W)"),
            ('漢', 2, "wide (W)"),
            ('\u{FF21}', 2, "fullwidth (F)"),
            ('\u{FF71}', 1, "halfwidth (H)"),
            ('\u{1F600}', 2, "emoji (W)"),
            ('\u{0301}', 0, "nonspacing mark (Mn)"),
            ('\u{20DD}', 0, "enclosing mark (Me)"),
            ('\u{302A}', 0, "nonspacing mark that is also W"),
            ('\u{200B}', 0, "zero width space"),
            ('\u{200D}', 0, "zero width joiner"),
            ('\u{FEFF}', 0, "zero width no-break space"),
            ('\u{2FFFD}', 2, "unassigned in plane 2 (defaults to W)"),
            ('\u{3FFFD}', 2, "unassigned in plane 3 (defaults to W)"),
            ('\u{E0080}', 1, "unassigned elsewhere (defaults to N)"),
            ('\u{10FFFF}', 1, "the last code point"),
            ('\t', 4, "tab"),
        ];
        for (c, want, what) in cases {
            assert_eq!(char_width(c), want, "U+{:04X} {what}", u32::from(c));
        }
    }

    // The width of a text is the sum over its characters, ASCII or not.
    #[test]
    fn width_of_text() {
        assert_eq!(str_width("program Hello;"), 14);
        assert_eq!(str_width("WriteLn('日本語');"), 18);
        assert_eq!(str_width("e\u{0301}"), 1);
        assert_eq!(str_width("a\tb"), 6);
        assert_eq!(str_width(""), 0);
    }

    // The runs start at U+0000, go up strictly, and each changes the width (the lookup relies on
    // the first; the generator keeps the others).
    #[test]
    fn runs_are_well_formed() {
        assert_eq!(WIDTH_RUNS[0] >> 2, 0);
        for (i, w) in WIDTH_RUNS.windows(2).enumerate() {
            assert!(w[0] >> 2 < w[1] >> 2, "run {i}");
            assert_ne!(w[0] & 0b11, w[1] & 0b11, "run {i}");
            assert!(w[1] & 0b11 <= 2, "run {}", i + 1);
        }
    }

    // The tables are made from the Unicode version of Rust's `char` (as the VM's tables are).
    #[test]
    fn unicode_version_matches_char() {
        assert_eq!(char::UNICODE_VERSION, crate::width_tables::UNICODE_VERSION);
    }
}
