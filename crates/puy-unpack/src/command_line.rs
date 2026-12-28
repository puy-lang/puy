//! The command line of a Windows process, which it gets as one text.

use std::ops::Range;

/// Where the first argument (after the program) of `line` is, with the white space before it; empty
/// at the end when there is none. The program ends at the first white space outside quotes; in an
/// argument, a quote after an odd number of backslashes is a character of it.
pub fn first_argument(line: &[u16]) -> Range<usize> {
    let is = |i: usize, c: u8| line.get(i) == Some(&u16::from(c));
    let space = |i: usize| is(i, b' ') || is(i, b'\t');
    let in_line = |i: usize| i < line.len() && line[i] != 0;
    let mut i = 0;
    let mut quoted = false;
    while in_line(i) && (quoted || !space(i)) {
        quoted ^= is(i, b'"');
        i += 1;
    }
    let start = i;
    while space(i) {
        i += 1;
    }
    quoted = false;
    let mut backslashes = 0;
    while in_line(i) && (quoted || !space(i)) {
        if is(i, b'"') && backslashes % 2 == 0 {
            quoted = !quoted;
        }
        backslashes = if is(i, b'\\') { backslashes + 1 } else { 0 };
        i += 1;
    }
    start..i
}

#[cfg(test)]
mod tests {
    use super::first_argument;

    // The first argument goes with its quotes, and what is before and after it stays as written.
    #[test]
    fn without_the_first_argument() {
        for (line, left) in [
            ("puy +0.4.0 run app.pas\0", "puy run app.pas\0"),
            (
                "\"C:\\a b\\puy.exe\"  \"+0.4.0\"  run \"a b\"\0",
                "\"C:\\a b\\puy.exe\"  run \"a b\"\0",
            ),
            ("puy\t+local\0", "puy\0"),
            ("puy \"a \\\" b\" c\0", "puy c\0"),
            ("puy\0", "puy\0"),
        ] {
            let mut units: Vec<u16> = line.encode_utf16().collect();
            units.drain(first_argument(&units));
            assert_eq!(String::from_utf16(&units).unwrap(), left, "{line}");
        }
    }
}
