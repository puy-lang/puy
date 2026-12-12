//! Unified diffs of two texts by lines (`puy test` snapshots, `docs/spec/test.md` 12;
//! `puy fmt --check`, `docs/spec/fmt.md` 6.2).

/// A line of a text for the diff: its text and whether a line break ends it.
type Line<'a> = (&'a str, bool);

fn split_lines(s: &str) -> Vec<Line<'_>> {
    let mut out: Vec<Line<'_>> = s
        .split_inclusive('\n')
        .map(|l| match l.strip_suffix('\n') {
            Some(t) => (t, true),
            None => (l, false),
        })
        .collect();
    out.shrink_to_fit();
    out
}

/// The most steps of the search for a middle snake ([`middle_snake`]): past it, the texts are
/// split where the search from the start got furthest, so that texts that differ throughout take
/// time proportional to their lines rather than to the square of their changes. The script is
/// then no longer the shortest, but it still turns one text into the other.
const MAX_SEARCH: isize = 256;
/// The lines kept around each change.
const CONTEXT: usize = 3;

/// The lines of a unified diff from `old` to `new` (without line breaks), with the names of the
/// two sides in the header.
pub(crate) fn unified_diff(old: &str, new: &str, old_name: &str, new_name: &str) -> Vec<String> {
    let a = split_lines(old);
    let b = split_lines(new);
    let ops = edit_script(&a, &b);
    let mut out = vec![format!("--- {old_name}"), format!("+++ {new_name}")];
    // Hunks: runs of changes with up to CONTEXT equal lines around them, two runs merged when
    // fewer than 2 * CONTEXT equal lines part them
    let changed: Vec<usize> = (0..ops.len()).filter(|&i| ops[i].0 != ' ').collect();
    let mut k = 0;
    while k < changed.len() {
        let start = changed[k].saturating_sub(CONTEXT);
        let mut end = changed[k];
        while k + 1 < changed.len() && changed[k + 1] - end <= 2 * CONTEXT {
            k += 1;
            end = changed[k];
        }
        let end = (end + CONTEXT + 1).min(ops.len());
        k += 1;
        let (a_start, b_start) = ops[..start].iter().fold((0, 0), |(x, y), op| match op.0 {
            ' ' => (x + 1, y + 1),
            '-' => (x + 1, y),
            _ => (x, y + 1),
        });
        let hunk = &ops[start..end];
        let a_len = hunk.iter().filter(|op| op.0 != '+').count();
        let b_len = hunk.iter().filter(|op| op.0 != '-').count();
        out.push(format!(
            "@@ -{} +{} @@",
            range(a_start, a_len),
            range(b_start, b_len)
        ));
        for &(mark, (text, newline)) in hunk {
            out.push(format!("{mark}{text}"));
            if !newline {
                out.push("\\ No newline at end of file".to_string());
            }
        }
    }
    out
}

/// A range of a hunk's header: the first line (from 1) and the count, the count left out when
/// it is 1, the line before when it is 0.
fn range(start: usize, len: usize) -> String {
    match len {
        0 => format!("{start},0"),
        1 => format!("{}", start + 1),
        _ => format!("{},{len}", start + 1),
    }
}

/// The lines of `a` and `b` in order, marked ` ` (in both), `-` (only in `a`) or `+` (only in
/// `b`): a shortest edit script, found by Myers's algorithm in linear space (time proportional to
/// the lines times the number of changes, so that two long texts with few differences are fast).
fn edit_script<'a>(a: &[Line<'a>], b: &[Line<'a>]) -> Vec<(char, Line<'a>)> {
    let mut ops = Vec::with_capacity(a.len().max(b.len()));
    diff_into(a, b, &mut ops);
    // In each run of changes, the lines removed before those added
    let mut start = 0;
    while start < ops.len() {
        let end = ops[start..]
            .iter()
            .position(|op| op.0 == ' ')
            .map_or(ops.len(), |n| start + n);
        ops[start..end].sort_by_key(|op| op.0 == '+');
        start = end + 1;
    }
    ops
}

/// Appends the edit script from `a` to `b` to `out`. Each step splits the texts at the middle
/// snake of the shortest script (as deep as the logarithm of the changes), or, past
/// [`MAX_SEARCH`], where the search got furthest (as deep as the lines over `MAX_SEARCH`).
fn diff_into<'a>(a: &[Line<'a>], b: &[Line<'a>], out: &mut Vec<(char, Line<'a>)>) {
    // The common lines at both ends
    let head = a.iter().zip(b).take_while(|(x, y)| x == y).count();
    let tail = a[head..]
        .iter()
        .rev()
        .zip(b[head..].iter().rev())
        .take_while(|(x, y)| x == y)
        .count();
    out.extend(a[..head].iter().map(|&l| (' ', l)));
    let (ma, mb) = (&a[head..a.len() - tail], &b[head..b.len() - tail]);
    if ma.is_empty() || mb.is_empty() {
        out.extend(ma.iter().map(|&l| ('-', l)));
        out.extend(mb.iter().map(|&l| ('+', l)));
    } else {
        let (x, y, u, v) = middle_snake(ma, mb);
        diff_into(&ma[..x], &mb[..y], out);
        out.extend(ma[x..u].iter().map(|&l| (' ', l)));
        diff_into(&ma[u..], &mb[v..], out);
    }
    out.extend(a[a.len() - tail..].iter().map(|&l| (' ', l)));
}

/// The middle snake of a shortest edit script from `a` to `b`, both not empty and differing in
/// their first lines and in their last: the run of common lines `a[x..u]` = `b[y..v]` that the
/// middle of the script goes through (Myers 1986, 4b). Returns `(x, y, u, v)`. Past
/// [`MAX_SEARCH`] steps, an empty run where the search from the start got furthest.
fn middle_snake(a: &[Line<'_>], b: &[Line<'_>]) -> (usize, usize, usize, usize) {
    let (n, m) = (a.len() as isize, b.len() as isize);
    let delta = n - m;
    let odd = delta % 2 != 0;
    let max = (n + m + 1) / 2;
    // The furthest `x` reached on each diagonal `k` (`x - y`), forward from the start and
    // backward from the end (there, `x` and `y` count from the ends)
    let off = max + 1;
    let mut forward = vec![0isize; (2 * off + 1) as usize];
    let mut backward = vec![0isize; (2 * off + 1) as usize];
    let at = |k: isize| (k + off) as usize;
    for d in 0..=max {
        // The furthest point of the search from the start: `(x + y, x, y)`
        let mut furthest = (0, 0, 0);
        for k in (-d..=d).step_by(2) {
            let mut x = if k == -d || (k != d && forward[at(k - 1)] < forward[at(k + 1)]) {
                forward[at(k + 1)]
            } else {
                forward[at(k - 1)] + 1
            };
            let (x0, y0) = (x, x - k);
            let mut y = y0;
            while x < n && y < m && a[x as usize] == b[y as usize] {
                x += 1;
                y += 1;
            }
            forward[at(k)] = x;
            // A point of the edit graph: the diagonals near its edges reach past them
            if x <= n && (0..=m).contains(&y) {
                furthest = furthest.max((x + y, x, y));
            }
            // The diagonal `k` going forward is `delta - k` going backward
            let back = delta - k;
            if odd && (-(d - 1)..=d - 1).contains(&back) && x + backward[at(back)] >= n {
                return (x0 as usize, y0 as usize, x as usize, y as usize);
            }
        }
        for k in (-d..=d).step_by(2) {
            let mut x = if k == -d || (k != d && backward[at(k - 1)] < backward[at(k + 1)]) {
                backward[at(k + 1)]
            } else {
                backward[at(k - 1)] + 1
            };
            let (x0, y0) = (x, x - k);
            let mut y = y0;
            while x < n && y < m && a[(n - 1 - x) as usize] == b[(m - 1 - y) as usize] {
                x += 1;
                y += 1;
            }
            backward[at(k)] = x;
            let ahead = delta - k;
            if !odd && (-d..=d).contains(&ahead) && x + forward[at(ahead)] >= n {
                return (
                    (n - x) as usize,
                    (m - y) as usize,
                    (n - x0) as usize,
                    (m - y0) as usize,
                );
            }
        }
        // Not at an end: the parts on both sides are smaller than the texts
        if d >= MAX_SEARCH && 0 < furthest.0 && furthest.0 < n + m {
            let (_, x, y) = furthest;
            return (x as usize, y as usize, x as usize, y as usize);
        }
    }
    unreachable!("the two searches meet within (n + m + 1) / 2 steps")
}

#[cfg(test)]
mod tests {
    use super::*;

    // A changed line among others shows as a hunk with up to three lines of context, and the
    // header counts the lines of each side.
    #[test]
    fn unified_diff_shows_a_hunk_with_context() {
        let old = "1\n2\n3\n4\n5\n6\n7\n8\n9\n";
        let new = "1\n2\n3\n4\nfive\n6\n7\n8\n9\n";
        assert_eq!(
            unified_diff(old, new, "a", "b"),
            [
                "--- a",
                "+++ b",
                "@@ -2,7 +2,7 @@",
                " 2",
                " 3",
                " 4",
                "-5",
                "+five",
                " 6",
                " 7",
                " 8"
            ]
        );
    }

    // Changes far apart make two hunks, each with its own context.
    #[test]
    fn unified_diff_splits_far_changes() {
        let old = "1\n2\n3\n4\n5\n6\n7\n8\n9\n10\n";
        let new = "0\n1\n2\n3\n4\n5\n6\n7\n8\n9\n";
        assert_eq!(
            unified_diff(old, new, "a", "b"),
            [
                "--- a",
                "+++ b",
                "@@ -1,3 +1,4 @@",
                "+0",
                " 1",
                " 2",
                " 3",
                "@@ -7,4 +8,3 @@",
                " 7",
                " 8",
                " 9",
                "-10"
            ]
        );
    }

    // A side with no line in the hunk is counted from the line before it (0 at the start).
    #[test]
    fn unified_diff_counts_an_empty_side_from_the_line_before() {
        assert_eq!(
            unified_diff("", "a\n", "x", "y"),
            ["--- x", "+++ y", "@@ -0,0 +1 @@", "+a"]
        );
        assert_eq!(
            unified_diff("a\nb\n", "a\n", "x", "y"),
            ["--- x", "+++ y", "@@ -1,2 +1 @@", " a", "-b"]
        );
    }

    // A last line without a line break is marked, so that only the line break may differ.
    #[test]
    fn unified_diff_marks_a_missing_final_line_break() {
        assert_eq!(
            unified_diff("a\nb", "a\nb\n", "x", "y"),
            [
                "--- x",
                "+++ y",
                "@@ -1,2 +1,2 @@",
                " a",
                "-b",
                "\\ No newline at end of file",
                "+b"
            ]
        );
    }

    // The script keeps both texts and is a shortest one: its common lines are as many as the
    // longest common subsequence, counted here by the table of lengths, on many small texts.
    #[test]
    fn edit_script_is_a_shortest_script() {
        let mut seed = 12345u32;
        let mut next = || {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
            (seed >> 16) as usize
        };
        const WORDS: [&str; 3] = ["a", "b", "c"];
        for case in 0..2000 {
            let a: Vec<Line<'_>> = (0..next() % 12)
                .map(|_| (WORDS[next() % 3], true))
                .collect();
            let b: Vec<Line<'_>> = (0..next() % 12)
                .map(|_| (WORDS[next() % 3], true))
                .collect();
            let ops = edit_script(&a, &b);
            let side = |skip: char| -> Vec<Line<'_>> {
                ops.iter()
                    .filter(|op| op.0 != skip)
                    .map(|op| op.1)
                    .collect()
            };
            assert_eq!(side('+'), a, "{case}");
            assert_eq!(side('-'), b, "{case}");
            let mut lcs = vec![vec![0usize; b.len() + 1]; a.len() + 1];
            for i in (0..a.len()).rev() {
                for j in (0..b.len()).rev() {
                    lcs[i][j] = if a[i] == b[j] {
                        lcs[i + 1][j + 1] + 1
                    } else {
                        lcs[i + 1][j].max(lcs[i][j + 1])
                    };
                }
            }
            let common = ops.iter().filter(|op| op.0 == ' ').count();
            assert_eq!(common, lcs[0][0], "{case}: {a:?} {b:?}");
        }
    }

    // Two long texts with a few changes far apart show only those changes (the table of the
    // longest common subsequence used before gave up past 16 million cells and showed every
    // line as removed and added).
    #[test]
    fn long_texts_with_few_changes_show_only_them() {
        let old: String = (0..6000).map(|i| format!("{i}\n")).collect();
        let new = old
            .replacen("0\n", "zero\n", 1)
            .replacen("\n3000\n", "\nthree thousand\n", 1)
            .replacen("\n5999\n", "\nlast\n", 1);
        let lines = unified_diff(&old, &new, "a", "b");
        let changed: Vec<&str> = lines[2..]
            .iter()
            .map(String::as_str)
            .filter(|l| l.starts_with(['-', '+', '@']))
            .collect();
        assert_eq!(
            changed,
            [
                "@@ -1,4 +1,4 @@",
                "-0",
                "+zero",
                "@@ -2998,7 +2998,7 @@",
                "-3000",
                "+three thousand",
                "@@ -5997,4 +5997,4 @@",
                "-5999",
                "+last"
            ]
        );
    }

    // Texts with many changes, of the same length or of very different lengths, still give a
    // script that turns one into the other past the bound of the search (the split stays inside
    // both texts).
    #[test]
    fn texts_with_many_changes_give_a_valid_script() {
        let every_other: String = (0..20000)
            .map(|i| {
                if i % 2 == 0 {
                    format!("{i}\n")
                } else {
                    format!("x{i}\n")
                }
            })
            .collect();
        let numbers: String = (0..20000).map(|i| format!("{i}\n")).collect();
        let others: String = (0..600).map(|i| format!("y{i}\n")).collect();
        let cases = [
            (numbers.as_str(), every_other.as_str()),
            ("q\nr\n", others.as_str()),
            (others.as_str(), "q\n"),
        ];
        for (idx, (old, new)) in cases.into_iter().enumerate() {
            let (a, b) = (split_lines(old), split_lines(new));
            let ops = edit_script(&a, &b);
            let side = |skip: char| -> Vec<Line<'_>> {
                ops.iter()
                    .filter(|op| op.0 != skip)
                    .map(|op| op.1)
                    .collect()
            };
            assert_eq!(side('+'), a, "{idx}");
            assert_eq!(side('-'), b, "{idx}");
        }
        // Random texts of a few words, long enough for the bound
        let mut seed = 777u32;
        let mut next = || {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
            (seed >> 16) as usize
        };
        const WORDS: [&str; 4] = ["a", "b", "c", "d"];
        for case in 0..100 {
            let a: Vec<Line<'_>> = (0..next() % 900)
                .map(|_| (WORDS[next() % 4], true))
                .collect();
            let b: Vec<Line<'_>> = (0..next() % 900)
                .map(|_| (WORDS[next() % 4], true))
                .collect();
            let ops = edit_script(&a, &b);
            let side = |skip: char| -> Vec<Line<'_>> {
                ops.iter()
                    .filter(|op| op.0 != skip)
                    .map(|op| op.1)
                    .collect()
            };
            assert_eq!(side('+'), a, "random {case}");
            assert_eq!(side('-'), b, "random {case}");
        }
    }
}
