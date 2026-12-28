//! The variable information section (`docs/spec/bytecode.md` 3.2, section 16): the variables of
//! each function and where they have no value yet, and what its handlers catch, for the report of
//! an uncaught exception (`docs/spec/exceptions.md` 7.3).

use super::ConstPool;
use crate::bytecode::op;
use crate::bytecode::vars::{CATCH_ALL, Catch, FuncVars, VarInfo};
use crate::ir::opt::names_only_to_read;
use crate::ir::{BlockId, Function, Inst, InstKind, Operand, Position, Reg};
use crate::sema::hir::VarKind;
use crate::sema::types::Ty;
use crate::syntax::ast::ParamMode;

/// A variable shown.
struct Shown {
    /// Its number in `Function::vars`.
    var: u32,
    /// The variable holding its cell, when a closure captured it.
    cell: Option<u32>,
    by_ref: bool,
    /// `VarInfo::from_value`.
    from_value: bool,
    /// Where it can be seen, when that is not the whole function (`VarReg::scope`).
    scope: Option<(Position, Position)>,
}

impl Shown {
    fn seen_at(&self, at: Position) -> bool {
        self.scope
            .is_none_or(|(start, end)| start <= at && at < end)
    }

    /// Whether a nested routine may write it. None sees an inline variable; an anonymous method
    /// does, but only once it is made, which uses the variable's cell ([`step`]).
    fn written_by_nested(&self, f: &Function) -> bool {
        self.scope.is_none() && f.vars[self.var as usize].shared
    }

    /// Control gets to `at` with the variable `assigned`: where its scope starts, it has no value
    /// (it may have had one in the last iteration of a loop), nor has it outside.
    fn arrive(&self, at: Position, assigned: bool) -> bool {
        assigned && self.seen_at(at) && self.scope.is_none_or(|(start, _)| start != at)
    }
}

/// Follows, as the code is laid out, where each variable is not assigned yet.
pub(super) struct VarTracker {
    shown: Vec<Shown>,
    /// Per block, per variable shown: whether some path to its start assigns it.
    assigned: Vec<Vec<bool>>,
    /// Where the instruction laid out next is in the function.
    here: Position,
    /// Per variable shown: whether it is assigned at the instruction laid out next.
    now: Vec<bool>,
    /// Per variable shown: where the range being laid out starts, when it is unassigned there.
    open: Vec<Option<usize>>,
    /// Per variable shown: the ranges, as indexes of instructions laid out.
    ranges: Vec<Vec<(usize, usize)>>,
    /// Per variable shown: where its scope starts and ends, as indexes of instructions laid out,
    /// once they are reached.
    scopes: Vec<(Option<usize>, Option<usize>)>,
}

impl VarTracker {
    pub(super) fn new(f: &Function) -> VarTracker {
        let shown = shown(f);
        let assigned = flow(f, &shown);
        let n = shown.len();
        VarTracker {
            shown,
            assigned,
            here: Position::default(),
            now: vec![true; n],
            open: vec![None; n],
            ranges: vec![Vec::new(); n],
            scopes: vec![(None, None); n],
        }
    }

    /// The block `b` starts at the instruction `at`.
    pub(super) fn block(&mut self, b: BlockId, at: usize) {
        let state = std::mem::take(&mut self.assigned[b as usize]);
        self.arrive(Position { block: b, inst: 0 }, state, at);
    }

    /// `inst` is laid out next, at the instruction `at`. While a call runs, a nested routine may
    /// have written the variables it uses: they count as assigned at the call itself.
    pub(super) fn before(&mut self, f: &Function, inst: &Inst, at: usize) {
        if !matches!(inst.kind, InstKind::Call { .. }) {
            return;
        }
        let state = self
            .shown
            .iter()
            .zip(&self.now)
            .map(|(s, &assigned)| assigned || s.written_by_nested(f))
            .collect();
        self.set(state, at);
    }

    /// `inst` was laid out, and the next instruction is `at`.
    pub(super) fn after(&mut self, f: &Function, inst: &Inst, at: usize) {
        let mut state = self.now.clone();
        step(f, &self.shown, inst, &mut state);
        let next = Position {
            inst: self.here.inst + 1,
            ..self.here
        };
        self.arrive(next, state, at);
    }

    /// The position `here` of the function, which control gets to in `state`, is at the
    /// instruction `at`.
    fn arrive(&mut self, here: Position, mut state: Vec<bool>, at: usize) {
        self.here = here;
        for ((s, assigned), scope) in self.shown.iter().zip(&mut state).zip(&mut self.scopes) {
            *assigned = s.arrive(here, *assigned);
            if let Some((start, end)) = s.scope {
                if start == here {
                    scope.0 = Some(at);
                }
                if end == here {
                    scope.1 = Some(at);
                }
            }
        }
        self.set(state, at);
    }

    fn set(&mut self, state: Vec<bool>, at: usize) {
        for (i, &assigned) in state.iter().enumerate() {
            // The ranges are those of the scope only
            match (assigned || !self.shown[i].seen_at(self.here), self.open[i]) {
                (true, Some(_)) => self.close(i, at),
                (false, None) => self.open[i] = Some(at),
                _ => {}
            }
        }
        self.now = state;
    }

    fn close(&mut self, i: usize, at: usize) {
        if let Some(from) = self.open[i].take()
            && from < at
        {
            self.ranges[i].push((from, at));
        }
    }

    /// The entry of the function, whose instructions are at the word positions `positions` (the
    /// last is the length of the code), and the types of its variables (their debug type numbers
    /// are not known yet; [`number`]).
    pub(super) fn finish(
        mut self,
        f: &Function,
        positions: &[usize],
        locals: &[(u16, String)],
        reg: impl Fn(Reg) -> u32,
        consts: &mut ConstPool<'_>,
    ) -> (FuncVars, Vec<Ty>) {
        let end = positions.len() - 1;
        for i in 0..self.shown.len() {
            self.close(i, end);
        }
        let mut types = Vec::with_capacity(self.shown.len());
        let vars = self
            .shown
            .iter()
            .zip(&self.ranges)
            .zip(&self.scopes)
            .filter_map(|((s, ranges), scope)| {
                let scope = match s.scope {
                    None => (0, end),
                    // One that ends with the code ends past the last block
                    Some(_) => (scope.0?, scope.1.unwrap_or(end)),
                };
                // Declared in code that was left out, or in none
                if scope.0 == scope.1 {
                    return None;
                }
                types.push(f.vars[s.var as usize].ty);
                let r = reg(Reg::Var(s.var));
                let local = locals
                    .iter()
                    .position(|l| u32::from(l.0) == r)
                    .expect("a variable shown has a name");
                Some(VarInfo {
                    local: local as u32,
                    ty: 0,
                    by_ref: s.by_ref,
                    from_value: s.from_value,
                    scope: (positions[scope.0] as u32, positions[scope.1] as u32),
                    unassigned: ranges
                        .iter()
                        .map(|&(a, b)| (positions[a] as u32, positions[b] as u32))
                        .collect(),
                })
            })
            .collect();
        let catches = f
            .tries
            .iter()
            .filter(|t| !t.finally)
            .map(|t| {
                t.clauses
                    .iter()
                    .map(|c| Catch {
                        ty: c.class.map_or(CATCH_ALL, |t| consts.ty(t)),
                        then: c.then,
                    })
                    .collect()
            })
            .collect();
        (FuncVars { vars, catches }, types)
    }
}

/// Gives the variables of `funcs` the debug type numbers of their types `types`: after the
/// functions are generated, so that the numbers `Assert` puts in its instructions stay small.
pub(super) fn number(funcs: &mut [FuncVars], types: &[Vec<Ty>], consts: &mut ConstPool<'_>) {
    let table = consts.table;
    for (f, types) in funcs.iter_mut().zip(types) {
        for (v, &ty) in f.vars.iter_mut().zip(types) {
            v.ty = consts.debug.number(table, ty);
        }
    }
}

/// The variables of `f` shown: the named ones but those of enclosing routines (shown in their
/// own frames), except in a closure, whose enclosing frame may be gone.
fn shown(f: &Function) -> Vec<Shown> {
    let nested = f.outer.is_some();
    f.vars
        .iter()
        .enumerate()
        .filter(|(_, v)| !v.name.is_empty())
        .filter(|(_, v)| match v.kind {
            VarKind::Hidden | VarKind::Cell { .. } => false,
            VarKind::Outer { .. } => !nested,
            _ => true,
        })
        .map(|(i, v)| {
            let cell = f
                .vars
                .iter()
                .position(|c| matches!(c.kind, VarKind::Cell { var, .. } if var.0 as usize == i))
                .map(|c| c as u32);
            let by_ref = match v.kind {
                VarKind::Param(ParamMode::Var | ParamMode::Out)
                | VarKind::RecordSelf
                | VarKind::Outer { .. } => true,
                // Their registers hold the value, of which the cell has a copy
                VarKind::SelfParam | VarKind::Param(ParamMode::Const) | VarKind::Exception => false,
                _ => cell.is_some(),
            };
            Shown {
                var: i as u32,
                cell,
                by_ref,
                from_value: by_ref && v.kind == VarKind::Param(ParamMode::Value),
                scope: v.scope,
            }
        })
        .collect()
}

fn names(inst: &Inst, r: Reg) -> bool {
    let mut found = false;
    inst.each_reg(|x| found |= x == r);
    found
}

/// Changes `state` (per variable shown, whether it is assigned) by `inst`.
fn step(f: &Function, shown: &[Shown], inst: &Inst, state: &mut [bool]) {
    let makes_cell = match (inst.op, &inst.kind) {
        (op::INTRINSIC, InstKind::Plain(ops)) => match ops.last() {
            Some(Operand::Imm(id)) => [
                op::intr::NEW_CELL,
                op::intr::NEW_CELL_REF,
                op::intr::NEW_CELL_OBJ,
                op::intr::CELL_REF,
            ]
            .iter()
            .any(|k| i64::from(*k) == *id),
            _ => false,
        },
        _ => false,
    };
    let call = matches!(inst.kind, InstKind::Call { .. });
    for (s, assigned) in shown.iter().zip(state) {
        if *assigned {
            continue;
        }
        let r = Reg::Var(s.var);
        *assigned = match s.cell {
            // Its cell written, or given to a closure that may write it
            Some(c) => !makes_cell && (names(inst, r) || names(inst, Reg::Var(c))),
            None => match &inst.kind {
                InstKind::Call { dst, .. } => *dst == Some(r),
                InstKind::Plain(_) => names(inst, r) && names_only_to_read(inst, r) != Some(true),
            },
        };
        // A nested routine may write it, before the call is over
        *assigned |= call && s.written_by_nested(f);
    }
}

/// Per block, per variable shown: whether some path from the entry to the start of the block
/// assigns it. Going into a handler, an exception may come from anywhere in its body.
fn flow(f: &Function, shown: &[Shown]) -> Vec<Vec<bool>> {
    let n = f.blocks.len();
    let params = f.params - u32::from(f.link);
    let entry: Vec<bool> = shown
        .iter()
        .map(|s| s.var < params || matches!(f.vars[s.var as usize].kind, VarKind::Outer { .. }))
        .collect();
    let mut start: Vec<Option<Vec<bool>>> = vec![None; n];
    start[0] = Some(entry);
    let mut work = vec![0 as BlockId];
    while let Some(b) = work.pop() {
        let mut state = start[b as usize]
            .clone()
            .expect("a block on the work list has a state");
        let block = &f.blocks[b as usize];
        let arrive = |inst: usize, state: &mut [bool]| {
            let at = Position {
                block: b,
                inst: inst as u32,
            };
            for (s, assigned) in shown.iter().zip(state) {
                *assigned = s.arrive(at, *assigned);
            }
        };
        arrive(0, &mut state);
        for (k, inst) in block.insts.iter().enumerate() {
            step(f, shown, inst, &mut state);
            arrive(k + 1, &mut state);
        }
        let mut targets: Vec<BlockId> = Vec::new();
        block.term.each_target(|t| targets.push(t));
        targets.extend(
            f.tries
                .iter()
                .filter(|t| (t.body.0..=t.body.1).contains(&b))
                .map(|t| t.handler.0),
        );
        for t in targets {
            let changed = match &mut start[t as usize] {
                None => {
                    start[t as usize] = Some(state.clone());
                    true
                }
                Some(old) => {
                    let mut changed = false;
                    for (o, i) in old.iter_mut().zip(&state) {
                        changed |= *i && !*o;
                        *o |= i;
                    }
                    changed
                }
            };
            if changed {
                work.push(t);
            }
        }
    }
    // A block nothing reaches is never run: no range covers it
    start
        .into_iter()
        .map(|s| s.unwrap_or_else(|| vec![true; shown.len()]))
        .collect()
}
