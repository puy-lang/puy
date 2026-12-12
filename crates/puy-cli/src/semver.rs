//! Version ranges of dependencies (`docs/spec/packages.md` 4, `docs/design/packages.md` 4).
//!
//! A range (`^1.2.3`, `>=1.2, <2`, ...) is parsed into a [`VersionSet`], a union of intervals of
//! versions; the resolver (`resolve`) works on that form (union, intersection, complement and
//! inclusion). Versions themselves are [`Version`] of the manifest.

pub use crate::manifest::Version;
use std::cmp::Ordering;

/// An error in a version range: the byte offset in the range text and a short English reason.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RangeError {
    pub offset: usize,
    pub message: String,
}

/// One end of an interval of versions.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Bound {
    Unbounded,
    Included(Version),
    Excluded(Version),
}

/// Compares two lower ends: an unbounded end is the lowest, and `Included(v)` comes before
/// `Excluded(v)`.
fn cmp_lower(a: &Bound, b: &Bound) -> Ordering {
    match (a, b) {
        (Bound::Unbounded, Bound::Unbounded) => Ordering::Equal,
        (Bound::Unbounded, _) => Ordering::Less,
        (_, Bound::Unbounded) => Ordering::Greater,
        (Bound::Included(x) | Bound::Excluded(x), Bound::Included(y) | Bound::Excluded(y)) => {
            x.cmp(y).then_with(|| {
                let rank = |b: &Bound| matches!(b, Bound::Excluded(_)) as u8;
                rank(a).cmp(&rank(b))
            })
        }
    }
}

/// Compares two upper ends: an unbounded end is the highest, and `Excluded(v)` comes before
/// `Included(v)`.
fn cmp_upper(a: &Bound, b: &Bound) -> Ordering {
    match (a, b) {
        (Bound::Unbounded, Bound::Unbounded) => Ordering::Equal,
        (Bound::Unbounded, _) => Ordering::Greater,
        (_, Bound::Unbounded) => Ordering::Less,
        (Bound::Included(x) | Bound::Excluded(x), Bound::Included(y) | Bound::Excluded(y)) => {
            x.cmp(y).then_with(|| {
                let rank = |b: &Bound| matches!(b, Bound::Included(_)) as u8;
                rank(a).cmp(&rank(b))
            })
        }
    }
}

/// Whether the interval from `lower` to `upper` holds a version.
fn non_empty(lower: &Bound, upper: &Bound) -> bool {
    match (lower, upper) {
        (Bound::Unbounded, _) | (_, Bound::Unbounded) => true,
        (Bound::Included(a), Bound::Included(b)) => a <= b,
        (Bound::Included(a) | Bound::Excluded(a), Bound::Included(b) | Bound::Excluded(b)) => a < b,
    }
}

/// The lower end of what lies just above `upper` (or the upper end of what lies just below a
/// lower end): `Included(v)` and `Excluded(v)` swap.
fn flip(b: &Bound) -> Bound {
    match b {
        Bound::Unbounded => Bound::Unbounded,
        Bound::Included(v) => Bound::Excluded(v.clone()),
        Bound::Excluded(v) => Bound::Included(v.clone()),
    }
}

/// A union of intervals of versions: sorted, disjoint and not touching each other, none empty.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
struct Intervals(Vec<(Bound, Bound)>);

impl Intervals {
    fn full() -> Intervals {
        Intervals(vec![(Bound::Unbounded, Bound::Unbounded)])
    }

    fn single(lower: Bound, upper: Bound) -> Intervals {
        if non_empty(&lower, &upper) {
            Intervals(vec![(lower, upper)])
        } else {
            Intervals::default()
        }
    }

    fn contains(&self, v: &Version) -> bool {
        let point = Bound::Included(v.clone());
        self.0.iter().any(|(lo, hi)| {
            cmp_lower(lo, &point) != Ordering::Greater && cmp_upper(&point, hi) != Ordering::Greater
        })
    }

    fn complement(&self) -> Intervals {
        let mut out = Vec::new();
        let mut start = Bound::Unbounded;
        for (lo, hi) in &self.0 {
            if *lo != Bound::Unbounded {
                let end = flip(lo);
                if non_empty(&start, &end) {
                    out.push((start, end));
                }
            }
            if *hi == Bound::Unbounded {
                return Intervals(out);
            }
            start = flip(hi);
        }
        out.push((start, Bound::Unbounded));
        Intervals(out)
    }

    fn intersection(&self, other: &Intervals) -> Intervals {
        let mut out = Vec::new();
        let (mut i, mut j) = (0, 0);
        while i < self.0.len() && j < other.0.len() {
            let (a_lo, a_hi) = &self.0[i];
            let (b_lo, b_hi) = &other.0[j];
            let lo = if cmp_lower(a_lo, b_lo) == Ordering::Greater {
                a_lo
            } else {
                b_lo
            };
            let hi = if cmp_upper(a_hi, b_hi) == Ordering::Less {
                a_hi
            } else {
                b_hi
            };
            if non_empty(lo, hi) {
                out.push((lo.clone(), hi.clone()));
            }
            if cmp_upper(a_hi, b_hi) == Ordering::Less {
                i += 1;
            } else {
                j += 1;
            }
        }
        Intervals(out)
    }

    fn union(&self, other: &Intervals) -> Intervals {
        self.complement()
            .intersection(&other.complement())
            .complement()
    }
}

/// A set of versions, as the resolver handles them. Releases and prereleases are kept apart, so
/// that a range can hold the prereleases of only the versions it names (`^1.0.0-beta` holds
/// `1.0.0-beta.2` but not `1.1.0-beta`; `docs/spec/packages.md` 4.2).
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct VersionSet {
    release: Intervals,
    pre: Intervals,
}

impl VersionSet {
    /// The set of every version.
    pub fn full() -> VersionSet {
        VersionSet {
            release: Intervals::full(),
            pre: Intervals::full(),
        }
    }

    /// The set of `v` alone.
    pub fn exact(v: &Version) -> VersionSet {
        let one = Intervals::single(Bound::Included(v.clone()), Bound::Included(v.clone()));
        if v.pre.is_empty() {
            VersionSet {
                release: one,
                pre: Intervals::default(),
            }
        } else {
            VersionSet {
                release: Intervals::default(),
                pre: one,
            }
        }
    }

    /// The versions from `lower` to `upper`, prereleases included.
    pub fn between(lower: Bound, upper: Bound) -> VersionSet {
        let both = Intervals::single(lower, upper);
        VersionSet {
            release: both.clone(),
            pre: both,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.release.0.is_empty() && self.pre.0.is_empty()
    }

    pub fn is_full(&self) -> bool {
        *self == VersionSet::full()
    }

    /// Whether the set holds every release (as `*` does, whatever prereleases it holds).
    pub fn holds_every_release(&self) -> bool {
        self.release == Intervals::full()
    }

    pub fn contains(&self, v: &Version) -> bool {
        if v.pre.is_empty() {
            self.release.contains(v)
        } else {
            self.pre.contains(v)
        }
    }

    pub fn complement(&self) -> VersionSet {
        VersionSet {
            release: self.release.complement(),
            pre: self.pre.complement(),
        }
    }

    pub fn intersection(&self, other: &VersionSet) -> VersionSet {
        VersionSet {
            release: self.release.intersection(&other.release),
            pre: self.pre.intersection(&other.pre),
        }
    }

    pub fn union(&self, other: &VersionSet) -> VersionSet {
        VersionSet {
            release: self.release.union(&other.release),
            pre: self.pre.union(&other.pre),
        }
    }

    /// The versions of `self` that are not in `other`.
    pub fn difference(&self, other: &VersionSet) -> VersionSet {
        self.intersection(&other.complement())
    }

    /// Whether every version of `self` is in `other`.
    pub fn is_subset(&self, other: &VersionSet) -> bool {
        self.difference(other).is_empty()
    }

    pub fn is_disjoint(&self, other: &VersionSet) -> bool {
        self.intersection(other).is_empty()
    }

    /// The set written as a range (`^1.2.0`, `>=1.0.0, <1.5.0`, `=1.2.3`, `*`); intervals that
    /// one range cannot hold are joined with ` or `, and an empty set is `<none>`. The releases
    /// are written; the prereleases only when the set holds no release.
    pub fn to_range_string(&self) -> String {
        if self.is_full() {
            return "*".to_string();
        }
        let shown = if self.release.0.is_empty() {
            &self.pre
        } else {
            &self.release
        };
        if shown.0.is_empty() {
            return "<none>".to_string();
        }
        let parts: Vec<String> = shown
            .0
            .iter()
            .map(|(lo, hi)| interval_string(lo, hi))
            .collect();
        parts.join(" or ")
    }

    /// The version this set holds alone, if it holds one version.
    pub fn single_version(&self) -> Option<&Version> {
        let shown = if self.release.0.is_empty() {
            &self.pre
        } else {
            &self.release
        };
        let other = if self.release.0.is_empty() {
            &self.release
        } else {
            &self.pre
        };
        match (shown.0.as_slice(), other.0.is_empty()) {
            ([(Bound::Included(a), Bound::Included(b))], true) if a == b => Some(a),
            _ => None,
        }
    }
}

fn interval_string(lo: &Bound, hi: &Bound) -> String {
    match (lo, hi) {
        (Bound::Unbounded, Bound::Unbounded) => "*".to_string(),
        (Bound::Included(a), Bound::Included(b)) if a == b => format!("={a}"),
        (Bound::Included(a), Bound::Excluded(b)) if caret_upper_full(a).as_ref() == Some(b) => {
            format!("^{a}")
        }
        _ => {
            let lower = match lo {
                Bound::Unbounded => None,
                Bound::Included(v) => Some(format!(">={v}")),
                Bound::Excluded(v) => Some(format!(">{v}")),
            };
            let upper = match hi {
                Bound::Unbounded => None,
                Bound::Included(v) => Some(format!("<={v}")),
                Bound::Excluded(v) => Some(format!("<{v}")),
            };
            lower
                .into_iter()
                .chain(upper)
                .collect::<Vec<_>>()
                .join(", ")
        }
    }
}

fn release(major: u64, minor: u64, patch: u64) -> Version {
    Version {
        major,
        minor,
        patch,
        pre: Vec::new(),
        build: Vec::new(),
    }
}

/// The lowest prerelease of `major.minor.patch` (`1.2.3-0`): the prereleases of a version are
/// the versions from it up to the release.
fn lowest_pre(major: u64, minor: u64, patch: u64) -> Version {
    Version {
        major,
        minor,
        patch,
        pre: vec!["0".to_string()],
        build: Vec::new(),
    }
}

/// The upper end of `^` for a version written with `parts` numbers (1 to 3): the first number
/// that is not 0 goes up, or the last one written when all are 0 (`^0.0.3` is `<0.0.4`, `^0.0`
/// is `<0.1.0`, `^0` is `<1.0.0`). `None` when the number would overflow.
fn caret_upper(major: u64, minor: u64, patch: u64, parts: usize) -> Option<Version> {
    if major > 0 || parts == 1 {
        Some(release(major.checked_add(1)?, 0, 0))
    } else if minor > 0 || parts == 2 {
        Some(release(0, minor.checked_add(1)?, 0))
    } else {
        Some(release(0, 0, patch.checked_add(1)?))
    }
}

fn caret_upper_full(v: &Version) -> Option<Version> {
    caret_upper(v.major, v.minor, v.patch, 3)
}

/// The operator of a comparator.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Op {
    Caret,
    Tilde,
    Exact,
    Greater,
    GreaterEq,
    Less,
    LessEq,
}

/// Parses a version range (`docs/spec/packages.md` 4.2). A bare version (`1.2`) is `^1.2`.
pub fn parse_range(text: &str) -> Result<VersionSet, RangeError> {
    let mut releases = Intervals::full();
    // The prerelease triples the comparators name: a prerelease is in the range only when it is
    // a prerelease of one of them
    let mut pre_allowed = Intervals::default();
    let mut pre_set = Intervals::full();
    let mut offset = 0;
    for part in text.split(',') {
        let (lower, upper, pre) = comparator(part, offset)?;
        let interval = Intervals::single(lower, upper);
        releases = releases.intersection(&interval);
        pre_set = pre_set.intersection(&interval);
        if let Some((major, minor, patch)) = pre {
            let own = Intervals::single(
                Bound::Included(lowest_pre(major, minor, patch)),
                Bound::Excluded(release(major, minor, patch)),
            );
            pre_allowed = pre_allowed.union(&own);
        }
        offset += part.len() + 1;
    }
    Ok(VersionSet {
        release: releases,
        pre: pre_set.intersection(&pre_allowed),
    })
}

type Comparator = (Bound, Bound, Option<(u64, u64, u64)>);

/// One comparator of a range, at `base` in the range text: its interval, and its triple when it
/// writes a prerelease.
fn comparator(part: &str, base: usize) -> Result<Comparator, RangeError> {
    let err = |at: usize, message: &str| RangeError {
        offset: base + at,
        message: message.into(),
    };
    let start = part.len() - part.trim_start().len();
    let body = part.trim();
    if let Some(at) = part.find('|') {
        return Err(err(
            at,
            "`||` is not supported; all comparators joined with `,` must hold",
        ));
    }
    if body.is_empty() {
        return Err(err(start, "expected a version"));
    }
    if body == "*" {
        return Ok((Bound::Unbounded, Bound::Unbounded, None));
    }
    let (op, op_len) = if body.starts_with(">=") {
        (Op::GreaterEq, 2)
    } else if body.starts_with("<=") {
        (Op::LessEq, 2)
    } else {
        match body.as_bytes()[0] {
            b'^' => (Op::Caret, 1),
            b'~' => (Op::Tilde, 1),
            b'=' => (Op::Exact, 1),
            b'>' => (Op::Greater, 1),
            b'<' => (Op::Less, 1),
            _ => (Op::Caret, 0),
        }
    };
    let after_op = &body[op_len..];
    let at = start + op_len + (after_op.len() - after_op.trim_start().len());
    let token = after_op.trim_start();
    if token.is_empty() {
        return Err(err(at, "expected a version"));
    }
    if let Some(i) = token.find('+') {
        return Err(err(
            at + i,
            "build metadata is not allowed in a version range",
        ));
    }
    let core_end = token.find('-').unwrap_or(token.len());
    let core = &token[..core_end];
    for (i, c) in core.char_indices() {
        if matches!(c, 'x' | 'X' | '*') {
            return Err(err(at + i, "wildcards such as `1.x` are not supported"));
        }
        if !(c.is_ascii_digit() || c == '.') {
            return Err(err(at + i, "unexpected character in a version"));
        }
    }
    let parts = core.split('.').count();
    if parts > 3 {
        return Err(err(at, "a version has at most three numbers"));
    }
    if core_end < token.len() && parts < 3 {
        return Err(err(
            at,
            "a prerelease needs a full version such as `1.2.3-beta`",
        ));
    }
    // A short version is read as the full one with zeros for the missing numbers, so that the
    // numbers and the prerelease follow the rules of a full version
    let full = format!("{core}{}{}", ".0".repeat(3 - parts), &token[core_end..]);
    let v = Version::parse(&full).ok_or_else(|| err(at, "invalid version"))?;
    let (major, minor, patch) = (v.major, v.minor, v.patch);
    let too_large = || err(at, "version number is too large");
    // The version just above every version that starts with the numbers written
    let next = || -> Option<Version> {
        match parts {
            1 => Some(release(major.checked_add(1)?, 0, 0)),
            2 => Some(release(major, minor.checked_add(1)?, 0)),
            _ => None,
        }
    };
    let pre = (!v.pre.is_empty()).then_some((major, minor, patch));
    let (lower, upper) = match op {
        Op::Caret => {
            let up = caret_upper(major, minor, patch, parts).ok_or_else(too_large)?;
            (Bound::Included(v), Bound::Excluded(up))
        }
        Op::Tilde => {
            let up = if parts == 1 {
                release(major.checked_add(1).ok_or_else(too_large)?, 0, 0)
            } else {
                release(major, minor.checked_add(1).ok_or_else(too_large)?, 0)
            };
            (Bound::Included(v), Bound::Excluded(up))
        }
        Op::Exact if parts == 3 => (Bound::Included(v.clone()), Bound::Included(v)),
        Op::Exact => (
            Bound::Included(v),
            Bound::Excluded(next().ok_or_else(too_large)?),
        ),
        Op::Greater if parts == 3 => (Bound::Excluded(v), Bound::Unbounded),
        Op::Greater => (
            Bound::Included(next().ok_or_else(too_large)?),
            Bound::Unbounded,
        ),
        Op::GreaterEq => (Bound::Included(v), Bound::Unbounded),
        Op::Less => (Bound::Unbounded, Bound::Excluded(v)),
        Op::LessEq if parts == 3 => (Bound::Unbounded, Bound::Included(v)),
        Op::LessEq => (
            Bound::Unbounded,
            Bound::Excluded(next().ok_or_else(too_large)?),
        ),
    };
    Ok((lower, upper, pre))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(text: &str) -> Version {
        Version::parse(text).expect("a test version is valid")
    }

    fn range(text: &str) -> VersionSet {
        parse_range(text).unwrap_or_else(|e| panic!("{text}: {e:?}"))
    }

    /// Checks which of `versions` a range holds; `inside` lists those it holds.
    fn check(text: &str, inside: &[&str], outside: &[&str]) {
        let set = range(text);
        for x in inside {
            assert!(set.contains(&v(x)), "{text} should hold {x}");
        }
        for x in outside {
            assert!(!set.contains(&v(x)), "{text} should not hold {x}");
        }
    }

    // Prereleases order by SemVer 2.0: numeric identifiers by value and before others, fewer
    // identifiers first, and a prerelease before its release.
    #[test]
    fn prerelease_order() {
        let order = [
            "1.0.0-0",
            "1.0.0-1",
            "1.0.0-2",
            "1.0.0-10",
            "1.0.0-alpha",
            "1.0.0-alpha.1",
            "1.0.0-alpha.beta",
            "1.0.0-beta",
            "1.0.0-beta.2",
            "1.0.0-beta.11",
            "1.0.0-rc.1",
            "1.0.0",
            "1.0.1-0",
            "1.0.1",
        ];
        for pair in order.windows(2) {
            assert!(v(pair[0]) < v(pair[1]), "{} < {}", pair[0], pair[1]);
        }
    }

    // Build metadata takes no part in the order, so versions that differ only there are equal.
    #[test]
    fn build_metadata_is_ignored() {
        assert_eq!(v("1.2.3+abc"), v("1.2.3+def"));
        assert_eq!(v("1.2.3-beta+1"), v("1.2.3-beta"));
        assert!(range("=1.2.3").contains(&v("1.2.3+build.5")));
    }

    // `^` raises the first number that is not 0.
    #[test]
    fn caret_bounds() {
        check(
            "^1.2.3",
            &["1.2.3", "1.9.0", "1.99.99"],
            &["1.2.2", "2.0.0", "2.0.0-0"],
        );
        check("^0.4.2", &["0.4.2", "0.4.9"], &["0.4.1", "0.5.0"]);
        check("^0.0.3", &["0.0.3"], &["0.0.2", "0.0.4"]);
        check("^0", &["0.0.0", "0.9.9"], &["1.0.0"]);
        check("^0.0", &["0.0.0", "0.0.9"], &["0.1.0"]);
        check("^1", &["1.0.0", "1.9.9"], &["0.9.9", "2.0.0"]);
        check("^1.2", &["1.2.0", "1.9.9"], &["1.1.9", "2.0.0"]);
    }

    // `~` allows patch updates, or minor updates when only the major number is written.
    #[test]
    fn tilde_bounds() {
        check("~1.2.3", &["1.2.3", "1.2.9"], &["1.2.2", "1.3.0"]);
        check("~1.2", &["1.2.0", "1.2.9"], &["1.1.9", "1.3.0"]);
        check("~1", &["1.0.0", "1.9.9"], &["0.9.9", "2.0.0"]);
    }

    // Comparators with fewer numbers read the missing ones as "any", like Cargo.
    #[test]
    fn comparator_bounds() {
        check("=1.2.3", &["1.2.3"], &["1.2.4", "1.2.2"]);
        check("=1.2", &["1.2.0", "1.2.9"], &["1.1.9", "1.3.0"]);
        check("=1", &["1.0.0", "1.9.9"], &["0.9.9", "2.0.0"]);
        check(">1.2.3", &["1.2.4", "9.0.0"], &["1.2.3"]);
        check(">1.2", &["1.3.0"], &["1.2.9"]);
        check(">1", &["2.0.0"], &["1.9.9"]);
        check(">=1.2", &["1.2.0", "5.0.0"], &["1.1.9"]);
        check("<2", &["1.9.9", "0.0.0"], &["2.0.0"]);
        check("<1.2.3", &["1.2.2"], &["1.2.3"]);
        check("<=2.1", &["2.1.9"], &["2.2.0"]);
        check("<=2.1.3", &["2.1.3"], &["2.1.4"]);
        check("*", &["0.0.0", "99.0.0"], &["1.0.0-beta"]);
        check(">=1.2, <1.5", &["1.2.0", "1.4.9"], &["1.1.9", "1.5.0"]);
        check(" >= 1.2 ,< 1.5 ", &["1.2.0", "1.4.9"], &["1.1.9", "1.5.0"]);
    }

    // A bare version is `^`: `1.2` is the same set as `^1.2`.
    #[test]
    fn bare_version_is_caret() {
        assert_eq!(range("1.2"), range("^1.2"));
        assert_eq!(range("0.4.2"), range("^0.4.2"));
        assert_eq!(range("1.2").to_range_string(), "^1.2.0");
    }

    // A prerelease is in a range only when a comparator writes a prerelease of the same
    // `MAJOR.MINOR.PATCH`.
    #[test]
    fn prereleases_need_an_explicit_comparator() {
        check(
            "^1.0.0-beta",
            &["1.0.0-beta", "1.0.0-beta.2", "1.0.0", "1.5.0"],
            &["1.0.0-alpha", "1.1.0-beta", "2.0.0-0"],
        );
        check("^1.0", &["1.0.0"], &["1.0.0-beta.2", "1.1.0-beta"]);
        check(
            ">=1.0.0-rc.1, <2",
            &["1.0.0-rc.2", "1.2.0"],
            &["1.0.0-rc.0", "1.2.0-rc.1"],
        );
        check("=1.0.0-beta", &["1.0.0-beta"], &["1.0.0-beta.1", "1.0.0"]);
    }

    // Errors carry the byte offset in the range text and a reason.
    #[test]
    fn range_errors() {
        let cases = [
            (
                "^1.0 || ^2.0",
                5,
                "`||` is not supported; all comparators joined with `,` must hold",
            ),
            ("1.x", 2, "wildcards such as `1.x` are not supported"),
            ("1.2.*", 4, "wildcards such as `1.x` are not supported"),
            (
                "=1.2.3+abc",
                6,
                "build metadata is not allowed in a version range",
            ),
            ("", 0, "expected a version"),
            (">=1.0,", 6, "expected a version"),
            (">=", 2, "expected a version"),
            (
                "1.2-beta",
                0,
                "a prerelease needs a full version such as `1.2.3-beta`",
            ),
            ("01.2", 0, "invalid version"),
            ("1.2.3.4", 0, "a version has at most three numbers"),
            ("v1.2", 0, "unexpected character in a version"),
            ("^1.2, >=a", 8, "unexpected character in a version"),
            ("=1.0.0-", 1, "invalid version"),
            ("^18446744073709551615", 1, "version number is too large"),
        ];
        for (text, offset, message) in cases {
            let e = parse_range(text).expect_err(text);
            assert_eq!((e.offset, e.message.as_str()), (offset, message), "{text}");
        }
    }

    // Union, intersection, complement and inclusion of sets.
    #[test]
    fn set_operations() {
        let a = range("^1.0");
        let b = range(">=1.5, <3");
        assert_eq!(a.intersection(&b).to_range_string(), "^1.5.0");
        assert_eq!(a.union(&b).to_range_string(), ">=1.0.0, <3.0.0");
        assert_eq!(a.complement().to_range_string(), "<1.0.0 or >=2.0.0");
        assert_eq!(a.difference(&b).to_range_string(), ">=1.0.0, <1.5.0");
        assert!(range("^1.2").is_subset(&a));
        assert!(!a.is_subset(&range("^1.2")));
        assert!(a.is_disjoint(&range("^2")));
        assert!(a.complement().complement() == a);
        assert!(a.union(&a.complement()).is_full());
        assert!(a.intersection(&a.complement()).is_empty());
        assert_eq!(VersionSet::exact(&v("1.2.3")).to_range_string(), "=1.2.3");
        assert_eq!(
            VersionSet::exact(&v("1.2.3-rc.1")).to_range_string(),
            "=1.2.3-rc.1"
        );
        assert_eq!(range("~1.2.3").to_range_string(), ">=1.2.3, <1.3.0");
        assert_eq!(range("<=2.1.3").to_range_string(), "<=2.1.3");
        assert_eq!(range(">1.2.3").to_range_string(), ">1.2.3");
        assert_eq!(range("*").to_range_string(), "*");
    }
}
