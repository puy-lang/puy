//! The readings of a file and the inactive branches (`docs/spec/fmt.md` 5.3).
//!
//! The first reading makes active what the compiler would with no `[defines]`. Each inactive
//! branch of a block at a boundary is then made active in another reading (the directive
//! processing told which branch to take: [`directives::process_selecting`]), up to
//! [`MAX_READINGS`] of them, and formatted there. A branch that does not parse when it is active
//! stays as it is. The output of the first reading has no lines for the branches formatted
//! elsewhere; their lines are taken from the reading that formatted them, between the line of the
//! directive opening the branch and that of the next directive of the block, which are lines of
//! their own (`docs/spec/fmt.md` 2.7), and put in. The printer marks where each directive is in
//! the output ([`Doc::Mark`](crate::doc::Doc::Mark)).

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use puy_core::diagnostics::{Code, Diagnostic, DiagnosticSink};
use puy_core::directives::{self, BuildConfig, DirectiveOutput, Placement, ProcessContext};
use puy_core::lexer;
use puy_core::parser::{self, ParseInput};
use puy_core::source::{SourceFile, SourceMap, TextRange, TextSize};
use puy_core::syntax::{SyntaxKind, SyntaxNode};

use crate::nesting::Nesting;
use crate::verify::SourceReading;
use crate::{FormatOutcome, NoIncludes, Unformatted, UnformattedReason, markers, print, rules};

/// The most readings after the first, to make the inactive branches active.
pub(crate) const MAX_READINGS: usize = 32;

/// One reading of the file: its tree and directives, with some branches chosen.
pub(crate) struct Reading {
    /// The branches chosen.
    pub(crate) selected: Vec<(TextSize, usize)>,
    pub(crate) root: SyntaxNode,
    dir: DirectiveOutput,
    /// The starts of the conditional blocks.
    block_starts: HashSet<TextSize>,
    /// The positions the parser reported W0005 at (directives outside a boundary), sorted.
    non_boundary: Vec<TextSize>,
    /// The errors of lexing, directives and parsing.
    pub(crate) errors: Vec<Diagnostic>,
    /// The starts of the inactive ranges.
    inactive: HashSet<TextSize>,
}

impl Reading {
    /// Whether the branch `b` is active in this reading.
    fn active(&self, b: &Branch) -> bool {
        self.block_starts.contains(&b.block) && !self.inactive.contains(&b.start())
    }
}

/// Reads `source` as the compiler does, with the defines of the first reading
/// (`docs/spec/fmt.md` 1.1) and the branches `selected` chosen. `Err` with the errors when the
/// file is refused outright: it is not UTF-8, or, without branches chosen, it has an error.
pub(crate) fn read(
    source: &[u8],
    selected: &[(TextSize, usize)],
) -> Result<Reading, Vec<Diagnostic>> {
    let mut sources = SourceMap::new();
    let file = sources.add(SourceFile::new("<input>", source.to_vec()));
    let mut sink = DiagnosticSink::new();
    let lexed = lexer::lex(file, sources.get(file), &mut sink, false);
    if lexed.is_invalid_utf8() {
        return Err(errors(sink));
    }
    let config = BuildConfig::default();
    // An included file holds only directives and comments (§5.8); it is not read, so that the
    // file formats the same wherever it is (`docs/spec/fmt.md` 1.1)
    let mut provider = NoIncludes;
    let dir = {
        let mut cx = ProcessContext {
            config: &config,
            provider: &mut provider,
            sources: &mut sources,
            sink: &mut sink,
            include_positions: Vec::new(),
        };
        directives::process_selecting(file, lexed.tokens, &mut cx, selected)
    };
    let parsed = parser::parse(
        &ParseInput {
            file,
            bytes: source,
            tokens: &dir.tokens,
            directives: &dir,
            invalid_utf8: false,
        },
        &mut sink,
    );
    if selected.is_empty() && sink.has_errors() {
        return Err(errors(sink));
    }
    let mut non_boundary: Vec<TextSize> = sink
        .iter()
        .filter(|d| d.code == Some(Code::W(5)))
        .filter_map(|d| d.primary.as_ref().map(|l| l.span.range.start()))
        .collect();
    non_boundary.sort_unstable();
    non_boundary.dedup();
    let inactive = dir
        .tokens
        .iter()
        .filter(|t| t.kind == SyntaxKind::INACTIVE)
        .map(|t| t.range.start())
        .collect();
    Ok(Reading {
        selected: selected.to_vec(),
        root: parsed.root,
        block_starts: dir.blocks.iter().map(|r| r.start()).collect(),
        dir,
        non_boundary,
        errors: errors(sink),
        inactive,
    })
}

/// The errors in `sink` (not its warnings, which are `puy check`'s to report).
fn errors(sink: DiagnosticSink) -> Vec<Diagnostic> {
    sink.into_sorted()
        .into_iter()
        .filter(|d| d.is_error())
        .collect()
}

/// A branch of a conditional block, inactive in some reading.
#[derive(Debug, Clone)]
struct Branch {
    /// The position of the directive opening the block.
    block: TextSize,
    /// Which branch of the block: 0 after the opening directive, one more after each `{$ELSE}`
    /// / `{$ELSEIF}`.
    index: usize,
    /// The source of the branch: from the end of the directive before it to the next one.
    range: TextRange,
    /// The positions of the directive before it and of the next one.
    open: TextSize,
    close: TextSize,
}

impl Branch {
    fn start(&self) -> TextSize {
        self.range.start()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    /// Not formatted yet. `solo`: to be made active alone, as it failed to parse with others
    /// and the error was in none of them.
    Pending { solo: bool },
    /// Formatted in the reading of this index.
    Done(usize),
    /// Does not parse when active.
    Unreadable,
}

/// The branches found so far and how far each is.
struct Branches {
    /// By start.
    all: BTreeMap<TextSize, Branch>,
    state: HashMap<TextSize, State>,
    /// The directives of each block found (by the position of its opening directive), in order.
    blocks: HashMap<TextSize, Vec<TextRange>>,
    /// The blocks of `blocks`, from their first directive to their last, by their starts.
    nesting: Nesting<TextSize>,
}

impl Branches {
    /// Takes in the blocks and inactive branches of `readings[at]` (formatted).
    fn learn(&mut self, readings: &[Reading], at: usize) {
        let reading = &readings[at];
        let tokens = &reading.dir.tokens;
        let block_of = |pos: TextSize| match reading.dir.placement_at(pos) {
            Some(Placement::Conditional { block_start }) => Some(block_start),
            _ => None,
        };
        // The directives of each block, counted as they come
        let mut seen: HashMap<TextSize, Vec<TextRange>> = HashMap::new();
        for (i, t) in tokens.iter().enumerate() {
            let Some(block) = block_of(t.range.start()) else {
                continue;
            };
            if t.kind == SyntaxKind::DIRECTIVE {
                seen.entry(block).or_default().push(t.range);
                continue;
            }
            // An inactive branch: between two directives of its block
            let (Some(open), Some(close)) =
                (i.checked_sub(1).map(|j| tokens[j]), tokens.get(i + 1))
            else {
                continue;
            };
            if open.kind != SyntaxKind::DIRECTIVE
                || close.kind != SyntaxKind::DIRECTIVE
                || reading.non_boundary.binary_search(&block).is_ok()
                || self.all.contains_key(&t.range.start())
            {
                continue;
            }
            let Some(index) = seen.get(&block).and_then(|d| d.len().checked_sub(1)) else {
                continue;
            };
            let branch = Branch {
                block,
                index,
                range: t.range,
                open: open.range.start(),
                close: close.range.start(),
            };
            // Active in an earlier reading: formatted there
            let state = readings[..at]
                .iter()
                .position(|r| r.active(&branch))
                .map_or(State::Pending { solo: false }, State::Done);
            self.state.insert(branch.start(), state);
            self.all.insert(branch.start(), branch);
        }
        for (block, dirs) in seen {
            self.blocks.entry(block).or_insert(dirs);
        }
        self.nesting = Nesting::new(self.blocks.iter().filter_map(|(&block, dirs)| {
            Some((
                TextRange::new(dirs.first()?.start(), dirs.last()?.end()),
                block,
            ))
        }));
    }

    fn pending(&self) -> impl Iterator<Item = &Branch> {
        self.all
            .values()
            .filter(|b| matches!(self.state[&b.start()], State::Pending { .. }))
    }

    /// The branches of the other blocks around the block opened at `block`: those to make
    /// active for it to be read.
    fn around(&self, block: TextSize) -> Vec<(TextSize, usize)> {
        let mut out = Vec::new();
        for &(_, outer) in self.nesting.before(block) {
            if outer == block {
                continue;
            }
            let dirs = &self.blocks[&outer];
            // The branch from the last directive starting at or before `block` to the next one
            let k = dirs.partition_point(|d| d.start() <= block);
            if let Some(k) = k.checked_sub(1)
                && dirs[k].end() <= block
                && dirs.get(k + 1).is_some_and(|next| block < next.start())
            {
                out.push((outer, k));
            }
        }
        out
    }

    /// The branches to make active in the next reading, outer blocks first, the first pending
    /// branch of each block (`docs/spec/fmt.md` 5.3): the starts of those chosen and the choice
    /// for the directive processing. A branch to read alone is read alone.
    fn choose(&self) -> (Vec<TextSize>, Vec<(TextSize, usize)>) {
        let solo = self
            .pending()
            .find(|b| self.state[&b.start()] == State::Pending { solo: true });
        let candidates: Vec<&Branch> = match solo {
            Some(b) => vec![b],
            None => {
                let mut c: Vec<&Branch> = self.pending().collect();
                c.sort_by_key(|b| (b.block, b.index));
                c
            }
        };
        let mut selected: BTreeMap<TextSize, usize> = BTreeMap::new();
        let mut chosen = Vec::new();
        for b in candidates {
            if selected.contains_key(&b.block) {
                continue;
            }
            let mut chain = self.around(b.block);
            chain.push((b.block, b.index));
            if chain
                .iter()
                .any(|(block, k)| selected.get(block).is_some_and(|x| x != k))
            {
                continue;
            }
            selected.extend(chain);
            chosen.push(b.start());
        }
        (chosen, selected.into_iter().collect())
    }

    /// Takes in a reading made with `chosen` made active that has errors. A branch read alone
    /// that fails does not parse, nor does the innermost branch active with it that holds the
    /// error. When
    /// several were read, the ones holding an error are read alone next, so that a branch is
    /// not lost to the others; when none holds one, all of them are.
    fn failed(&mut self, reading: &Reading, chosen: &[TextSize]) {
        let active: Vec<&Branch> = self.pending().filter(|b| reading.active(b)).collect();
        let mut culprits: Vec<TextSize> = Vec::new();
        for e in &reading.errors {
            let Some(at) = e.primary.as_ref().map(|l| l.span.range.start()) else {
                continue;
            };
            let innermost = active
                .iter()
                .filter(|b| b.range.contains_inclusive(at))
                .min_by_key(|b| b.range.len());
            culprits.extend(innermost.map(|b| b.start()));
        }
        if let [only] = chosen {
            // Read again, it would be read with the same branches around it
            culprits.push(*only);
            for p in culprits {
                self.state.insert(p, State::Unreadable);
            }
            return;
        }
        if culprits.is_empty() {
            culprits = active.iter().map(|b| b.start()).collect();
        }
        for p in culprits {
            self.state.insert(p, State::Pending { solo: true });
        }
    }
}

/// The output of one reading, before the lines of the branches formatted elsewhere are put in.
struct Output {
    text: String,
    /// Where each directive is in `text`: the end of its text.
    marks: HashMap<TextSize, usize>,
    unformatted: Vec<Unformatted>,
    warnings: Vec<Diagnostic>,
}

fn format_reading(
    reading: &Reading,
    text: &str,
    filled: &HashSet<TextSize>,
    width: usize,
) -> Output {
    let toks = rules::all_tokens(&reading.root);
    let markers = markers::find(&toks, &reading.dir.placements);
    let (doc, unformatted) = rules::source_file(
        &reading.root,
        toks,
        text,
        rules::DirectiveInfo {
            placements: &reading.dir.placements,
            blocks: &reading.dir.blocks,
            non_boundary: &reading.non_boundary,
            off: &markers.off,
            filled,
        },
    );
    let (out, marks) = print::print_marked(&doc, width);
    Output {
        text: out,
        marks: marks.into_iter().collect(),
        unformatted,
        warnings: markers.warnings,
    }
}

/// Formats the file read first as `first`: reads its inactive branches, formats the readings
/// and joins them (`docs/spec/fmt.md` 5.3).
pub(crate) fn format_all(first: Reading, source: &[u8], text: &str, width: usize) -> FormatOutcome {
    let mut readings = vec![first];
    let mut branches = Branches {
        all: BTreeMap::new(),
        state: HashMap::new(),
        blocks: HashMap::new(),
        nesting: Nesting::new([]),
    };
    branches.learn(&readings, 0);
    for _ in 0..MAX_READINGS {
        let (chosen, selected) = branches.choose();
        if chosen.is_empty() {
            break;
        }
        let reading = read(source, &selected).expect("a reading with branches chosen is kept");
        if !reading.errors.is_empty() {
            branches.failed(&reading, &chosen);
            continue;
        }
        let at = readings.len();
        let done: Vec<TextSize> = branches
            .pending()
            .filter(|b| reading.active(b))
            .map(Branch::start)
            .collect();
        for p in &done {
            branches.state.insert(*p, State::Done(at));
        }
        // A chosen branch not active after all: left as it is
        for p in &chosen {
            if !done.contains(p) {
                branches.state.insert(*p, State::Unreadable);
            }
        }
        readings.push(reading);
        branches.learn(&readings, at);
    }
    // The branches formatted in a later reading whose lines can be taken out of it
    let mut filled: HashMap<TextSize, usize> = branches
        .state
        .iter()
        .filter_map(|(p, s)| match s {
            State::Done(at) if *at > 0 => Some((*p, *at)),
            _ => None,
        })
        .collect();
    // The branches active in the first reading: formatted there, so another reading leaves them
    // out like those it takes from elsewhere, whatever their lines look like there
    let first_reading: Vec<TextSize> = branches
        .state
        .iter()
        .filter(|(_, s)| **s == State::Done(0))
        .map(|(p, _)| *p)
        .collect();
    let outputs = loop {
        let set: HashSet<TextSize> = filled.keys().chain(&first_reading).copied().collect();
        let used: BTreeSet<usize> = std::iter::once(0).chain(filled.values().copied()).collect();
        let outputs: HashMap<usize, Output> = used
            .iter()
            .map(|&r| (r, format_reading(&readings[r], text, &set, width)))
            .collect();
        let lost: Vec<TextSize> = filled
            .iter()
            .filter(|(p, at)| {
                let b = &branches.all[*p];
                let marks = &outputs[*at].marks;
                !(marks.contains_key(&b.open) && marks.contains_key(&b.close))
            })
            .map(|(p, _)| *p)
            .collect();
        if lost.is_empty() {
            break outputs;
        }
        for p in lost {
            // Its lines cannot be cut out of the reading: output as it is (5.3)
            filled.remove(&p);
            branches.state.insert(p, State::Unreadable);
        }
    };
    let join = Join::new(&readings, &branches, &outputs, &filled);
    let formatted = join.lines(0, 0, outputs[&0].text.len());
    // What each reading reports of the parts of the output it made
    let mut unformatted: Vec<Unformatted> = Vec::new();
    let mut warnings: Vec<Diagnostic> = Vec::new();
    for (&r, output) in &outputs {
        unformatted.extend(
            output
                .unformatted
                .iter()
                .filter(|u| join.owner(u.range.start()) == r)
                .cloned(),
        );
        warnings.extend(
            output
                .warnings
                .iter()
                .filter(|d| {
                    d.primary
                        .as_ref()
                        .is_some_and(|l| join.owner(l.span.range.start()) == r)
                })
                .cloned(),
        );
    }
    for b in branches.all.values() {
        let reason = match branches.state[&b.start()] {
            State::Unreadable => UnformattedReason::InactiveBranch,
            State::Pending { .. } => UnformattedReason::BranchLimit,
            State::Done(_) => continue,
        };
        // Not when a range kept for another reason holds it already
        if let Some(range) = trimmed(text, b.range)
            && !unformatted.iter().any(|u| u.range.contains_range(range))
        {
            unformatted.push(Unformatted { range, reason });
        }
    }
    unformatted.sort_by_key(|u| (u.range.start(), u.range.end(), u.reason.name()));
    unformatted.dedup();
    warnings.sort_by_key(|d| d.primary.as_ref().map(|l| l.span.range.start()));
    let mut used: Vec<usize> = outputs.keys().copied().collect();
    used.sort_unstable();
    FormatOutcome {
        text: Some(formatted),
        diagnostics: warnings,
        unformatted,
        readings: used
            .iter()
            .map(|&r| SourceReading::new(&readings[r]))
            .collect(),
        fragment: None,
    }
}

/// The range of `range` in `text` without the spaces and line breaks at its ends, or `None` when
/// it holds nothing else.
fn trimmed(text: &str, range: TextRange) -> Option<TextRange> {
    let s = &text[range];
    let blank = |c: char| c.is_ascii_whitespace();
    let start = s.len() - s.trim_start_matches(blank).len();
    let end = s.trim_end_matches(blank).len();
    (start < end).then(|| {
        TextRange::new(
            range.start() + TextSize::from(u32::try_from(start).expect("a source fits in u32")),
            range.start() + TextSize::from(u32::try_from(end).expect("a source fits in u32")),
        )
    })
}

/// Puts the lines of the branches formatted in other readings into the output of a reading.
struct Join<'a> {
    branches: &'a Branches,
    outputs: &'a HashMap<usize, Output>,
    filled: &'a HashMap<TextSize, usize>,
    /// For the output of each reading, the branches it left out to put in from another reading:
    /// where their opening directives are in it and their starts, in the order of the output.
    put_in: HashMap<usize, Vec<(usize, TextSize)>>,
    /// The branches put in, by their ranges in the source, with the readings that formatted them.
    nesting: Nesting<usize>,
}

impl<'a> Join<'a> {
    fn new(
        readings: &[Reading],
        branches: &'a Branches,
        outputs: &'a HashMap<usize, Output>,
        filled: &'a HashMap<TextSize, usize>,
    ) -> Join<'a> {
        let put_in = outputs
            .iter()
            .map(|(&r, output)| {
                let mut at: Vec<(usize, TextSize)> = filled
                    .iter()
                    .filter(|(p, s)| **s != r && readings[r].inactive.contains(*p))
                    .filter_map(|(p, _)| Some((*output.marks.get(&branches.all[p].open)?, *p)))
                    .collect();
                at.sort_unstable();
                (r, at)
            })
            .collect();
        let nesting = Nesting::new(filled.iter().map(|(p, &s)| (branches.all[p].range, s)));
        Join {
            branches,
            outputs,
            filled,
            put_in,
            nesting,
        }
    }

    /// The output of the reading `r` from the byte `from` to `to`, with the branches it left out
    /// put in. A branch goes right after its opening directive: the rest of the line of that
    /// directive (a comment) and its lines, as the reading that formatted it laid them out, up
    /// to the line break before its next directive. The branches nest in the source, so this
    /// goes deeper at each step.
    fn lines(&self, r: usize, from: usize, to: usize) -> String {
        let output = &self.outputs[&r];
        let all = &self.put_in[&r];
        let at =
            &all[all.partition_point(|&(m, _)| m < from)..all.partition_point(|&(m, _)| m < to)];
        let mut out = String::new();
        let mut pos = from;
        for &(m, p) in at {
            out.push_str(&output.text[pos..m]);
            let b = &self.branches.all[&p];
            let s = self.filled[&p];
            let other = &self.outputs[&s];
            let start = other.marks[&b.open];
            let end = other.text[..other.marks[&b.close]]
                .rfind('\n')
                .filter(|&n| n >= start)
                .unwrap_or(start);
            out.push_str(&self.lines(s, start, end));
            pos = m;
        }
        out.push_str(&output.text[pos..to]);
        out
    }

    /// The reading whose output holds the position `pos` of the source: the one that formatted
    /// the innermost branch around it put in, else the first.
    fn owner(&self, pos: TextSize) -> usize {
        self.nesting
            .before(pos)
            .find(|(range, _)| range.contains(pos))
            .map_or(0, |&(_, s)| s)
    }
}
