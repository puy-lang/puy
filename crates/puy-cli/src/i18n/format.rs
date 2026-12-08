//! The arguments a `Format` string reads (`docs/spec/semantics.md` 5.3), for the format check of
//! `puy i18n check` (`docs/spec/i18n.md` 5.2).

/// The arguments the format specifiers of `text` read: (argument number from 0, kind), sorted
/// and without repeats. The kind is the lowercase letter of the specifier, or `*` for a width or
/// precision taken from an argument. `None` when `text` has no specifier (`%%` does not count) or
/// is not a valid format string.
pub(super) fn arguments(text: &str) -> Option<Vec<(usize, char)>> {
    let chars: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let mut next = 0usize;
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        i += 1;
        if c != '%' {
            continue;
        }
        if chars.get(i) == Some(&'%') {
            i += 1;
            continue;
        }
        let mut tok = number(&chars, &mut i, &mut next, &mut out);
        if chars.get(i) == Some(&':') {
            // An index moves the position of the next argument
            let Some(Num::Digits(n)) = tok else {
                return None;
            };
            next = n;
            i += 1;
            tok = None;
        }
        if tok.is_none() {
            if chars.get(i) == Some(&'-') {
                i += 1;
            }
            number(&chars, &mut i, &mut next, &mut out);
        }
        if chars.get(i) == Some(&'.') {
            i += 1;
            number(&chars, &mut i, &mut next, &mut out);
        }
        let kind = chars.get(i)?.to_ascii_lowercase();
        i += 1;
        if !matches!(kind, 'd' | 'u' | 'x' | 's' | 'f' | 'e' | 'g' | 'n') {
            return None;
        }
        out.push((next, kind));
        next += 1;
    }
    if out.is_empty() {
        return None;
    }
    out.sort_unstable();
    out.dedup();
    Some(out)
}

enum Num {
    Digits(usize),
    Star,
}

/// Reads a width, precision or index: digits, or `*`, which reads the next argument.
fn number(
    chars: &[char],
    i: &mut usize,
    next: &mut usize,
    out: &mut Vec<(usize, char)>,
) -> Option<Num> {
    if chars.get(*i) == Some(&'*') {
        *i += 1;
        out.push((*next, '*'));
        *next += 1;
        return Some(Num::Star);
    }
    let start = *i;
    while chars.get(*i).is_some_and(char::is_ascii_digit) {
        *i += 1;
    }
    if start == *i {
        return None;
    }
    let digits: String = chars[start..*i].iter().collect();
    // A number too large for an index is not a valid argument position
    Some(Num::Digits(digits.parse().unwrap_or(usize::MAX)))
}

#[cfg(test)]
mod tests {
    use super::arguments;

    // Each specifier reads the next argument, an index moves the position, and `*` reads an
    // argument of its own, as `Format` does.
    #[test]
    fn arguments_follow_the_rules_of_format() {
        for (text, expected) in [
            ("%s and %d", Some(vec![(0, 's'), (1, 'd')])),
            ("%1:s %0:s %s", Some(vec![(0, 's'), (1, 's')])),
            ("%*d", Some(vec![(0, '*'), (1, 'd')])),
            ("%-10.*F", Some(vec![(0, '*'), (1, 'f')])),
            ("100%% done", None),
            ("plain", None),
            ("%m", None),
            ("%5", None),
            ("%*:d", None),
        ] {
            assert_eq!(arguments(text), expected, "{text}");
        }
    }
}
