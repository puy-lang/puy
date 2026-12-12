//! Ranges that nest, to find those around a position without looking at them all: the
//! conditional blocks of a file and the branches of the blocks (`docs/spec/fmt.md` 5.3). A file
//! with many blocks would otherwise take time quadratic in their number.

use puy_core::source::{TextRange, TextSize};

/// Ranges that nest (two of them are apart, or one holds the other), each with a value.
pub(crate) struct Nesting<T> {
    /// By start; of two with the same start, the longer (outer) first.
    ranges: Vec<(TextRange, T)>,
    /// The index of the innermost range holding each, if any.
    parent: Vec<Option<usize>>,
}

impl<T> Nesting<T> {
    pub(crate) fn new(items: impl IntoIterator<Item = (TextRange, T)>) -> Nesting<T> {
        let mut ranges: Vec<(TextRange, T)> = items.into_iter().collect();
        ranges.sort_by_key(|(r, _)| (r.start(), std::cmp::Reverse(r.end())));
        let mut parent = Vec::with_capacity(ranges.len());
        let mut open: Vec<usize> = Vec::new();
        for (i, (r, _)) in ranges.iter().enumerate() {
            while open
                .last()
                .is_some_and(|&o| !ranges[o].0.contains_range(*r))
            {
                open.pop();
            }
            parent.push(open.last().copied());
            open.push(i);
        }
        Nesting { ranges, parent }
    }

    /// The ranges that start at `pos` or before it, innermost first, among them all those that
    /// hold `pos`: the innermost range starting at or before `pos` and the ranges around it.
    /// The caller tells which of them hold `pos` in its own sense (with or without the ends).
    pub(crate) fn before(&self, pos: TextSize) -> impl Iterator<Item = &(TextRange, T)> {
        // A range that holds `pos` holds the last one to start at or before `pos`, as they nest
        let last = self
            .ranges
            .partition_point(|(r, _)| r.start() <= pos)
            .checked_sub(1);
        std::iter::successors(last, |&i| self.parent[i]).map(|i| &self.ranges[i])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn range(a: u32, b: u32) -> TextRange {
        TextRange::new(a.into(), b.into())
    }

    // The ranges around a position are found through the parents of the last range to start
    // before it, past the siblings that ended earlier.
    #[test]
    fn finds_the_ranges_around_a_position_past_earlier_siblings() {
        let n = Nesting::new([
            (range(20, 30), 'c'),
            (range(0, 100), 'a'),
            (range(10, 50), 'b'),
            (range(35, 40), 'd'),
            (range(10, 15), 'e'),
        ]);
        let around = |pos: u32| -> String {
            n.before(pos.into())
                .filter(|(r, _)| r.contains(pos.into()))
                .map(|(_, v)| *v)
                .collect()
        };
        assert_eq!(around(5), "a");
        assert_eq!(around(12), "eba");
        assert_eq!(around(25), "cba");
        assert_eq!(around(42), "ba");
        assert_eq!(around(60), "a");
        assert_eq!(around(100), "");
    }
}
