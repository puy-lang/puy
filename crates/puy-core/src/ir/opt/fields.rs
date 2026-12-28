//! Rule 17: one read of a field in place of several in a block (`docs/design/vm.md` 3.15).
//!
//! `FItems[I] * FItems[I]` reads the field `FItems` of the instance twice (`ObjGet`). The second
//! read gives what the first gave, and raises nothing, when nothing between may have written that
//! field of any instance (another variable may hold the same one), destroyed an instance, lent a
//! field, called a routine or changed the register holding the instance ([`keeps_fields`]).
//! Another task only runs when this one waits (`docs/spec/tasks.md` 2.1), which it does in a call.
//!
//! [`groups`] finds the reads giving one value (a read of a field of an instance that is itself
//! such a value is found too: `FLeft.Count + FLeft.Count`). The value then stays in one
//! register, the holder, which the instructions after the later reads name instead of theirs:
//! - the register of the first read, when nothing writes it up to the last of those instructions;
//! - else a register of its own below the stack of temporaries (as rule 10's constants), written
//!   by the first read.
//!
//! A read whose own register is wanted (a variable, a call's argument, an instruction needing its
//! operands in a row, a use in another block) becomes a `Move` from the holder; the others go.
//!
//! The value of a managed field is borrowed, not counted (`docs/design/lifetime.md` 3.3). The
//! later reads give the same borrowed value, and the instructions using it stay where they were,
//! so it is used no later than before.
//!
//! The rule follows the registers codegen gives, not the names: temporaries share registers
//! ([`Ctx::reg`]).

use super::checks::keeps_instances;
use super::flow::{Flow, Marks, read_later, writes_without_reading_first};
use super::{Ctx, Use, as_move, operand_use, term_reads, unnamed_after};
use crate::bytecode::op;
use crate::ir::inline::registers;
use crate::ir::{Function, Inst, InstKind, Operand, Reg, Temp, TempKind};
use crate::sema::types::Ty;

/// `ObjGet d, o, k`: `(d, o, k)`.
fn field_read(inst: &Inst) -> Option<(Reg, Reg, i64)> {
    match (inst.op, &inst.kind) {
        (op::OBJ_GET, InstKind::Plain(ops)) => match ops[..] {
            [Operand::Reg(d), Operand::Reg(o), Operand::Imm(k)] => Some((d, o, k)),
            _ => None,
        },
        _ => None,
    }
}

/// Whether an instruction leaves every field of every instance as it is, but for the one an
/// `ObjSet` names: it destroys no instance ([`keeps_instances`]) and writes nothing through a
/// reference or a cursor, which may lead into an instance.
fn keeps_fields(inst: &Inst) -> bool {
    keeps_instances(inst) && !matches!(inst.op, op::STORE_REF | op::REF_FIELD_SET | op::SLOT_SET)
}

/// The registers an instruction of [`keeps_fields`] may write: its first operand's, and for a
/// cursor (`ElemAt`) the next one.
fn written(ctx: &Ctx, inst: &Inst) -> Option<(u32, u32)> {
    let InstKind::Plain(ops) = &inst.kind else {
        return None;
    };
    match (named_use(inst), ops.first()) {
        (Some(Use::Reads), _) => None,
        (_, Some(Operand::Reg(r))) => {
            let p = ctx.reg(*r);
            Some((p, p + u32::from(inst.op == op::ELEM_AT)))
        }
        _ => None,
    }
}

/// The instance a field is read from.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Object {
    /// The one in this register, not written since.
    Register(u32),
    /// The value of this group.
    Group(usize),
}

/// The reads of one value: the places of the `ObjGet`s in the block, in order.
type Group = Vec<usize>;

/// The groups of the field reads of a block, in the order of their first reads (so that a group
/// comes after that of the instance its fields are read from).
fn groups(ctx: &Ctx, insts: &[Inst]) -> Vec<Group> {
    let mut groups: Vec<Group> = Vec::new();
    // The fields whose value is known, and the registers holding the value of a group
    let mut known: Vec<(Object, i64, usize)> = Vec::new();
    let mut holding: Vec<(u32, usize)> = Vec::new();
    for (i, inst) in insts.iter().enumerate() {
        if !keeps_fields(inst) {
            known.clear();
            holding.clear();
            continue;
        }
        let held = |r: Reg, holding: &[(u32, usize)]| {
            let p = ctx.reg(r);
            holding.iter().find(|h| h.0 == p).map(|h| h.1)
        };
        // The value the instruction writes, if it is that of a group
        let mut value = None;
        let mut read = None;
        if let Some((_, o, k)) = field_read(inst) {
            let object = held(o, &holding).map_or(Object::Register(ctx.reg(o)), Object::Group);
            let group = match known.iter().find(|e| e.0 == object && e.1 == k) {
                Some(e) => {
                    groups[e.2].push(i);
                    e.2
                }
                None => {
                    groups.push(vec![i]);
                    read = Some((object, k, groups.len() - 1));
                    groups.len() - 1
                }
            };
            value = Some(group);
        } else if let Some((_, x)) = as_move(inst) {
            value = held(x, &holding);
        } else if let (op::OBJ_SET, InstKind::Plain(ops)) = (inst.op, &inst.kind) {
            // The field of any instance: another register may hold the same one
            known.retain(|e| Operand::Imm(e.1) != ops[1]);
        }
        known.extend(read);
        if let Some((from, to)) = written(ctx, inst) {
            holding.retain(|h| !(from..=to).contains(&h.0));
            known.retain(|e| !matches!(e.0, Object::Register(p) if (from..=to).contains(&p)));
            holding.extend(value.map(|g| (from, g)));
        }
    }
    groups
}

/// [`operand_use`], and `ChkIndex`, which only reads its two registers.
fn named_use(inst: &Inst) -> Option<Use> {
    if inst.op == op::CHK_INDEX {
        return Some(Use::Reads);
    }
    operand_use(inst)
}

/// Where the value a read leaves in its register is used.
struct Uses {
    /// The operands that may name another register: `(instruction, operand)`.
    movable: Vec<(usize, usize)>,
    /// Whether the block's terminator reads it (and may read another register instead).
    term: bool,
    /// Whether anything else may use it, so that the register must hold it.
    in_place: bool,
}

/// What the rule needs of the function, made when a block has something to do.
struct Around {
    flow: Flow,
    marks: Marks,
    /// No instruction taken away (for [`read_later`]).
    gone: Vec<Vec<bool>>,
}

/// The uses of the value `insts[at]` reads into `d`, up to where its register is written again.
fn uses(f: &Function, ctx: &Ctx, around: &mut Around, b: usize, at: usize, d: Reg) -> Uses {
    let insts = &f.blocks[b].insts;
    let p = ctx.reg(d);
    let mut movable = Vec::new();
    let stop = |movable, in_place| Uses {
        movable,
        term: false,
        in_place,
    };
    // A variable holds its value for whatever names it
    if !matches!(d, Reg::Temp(_)) {
        return stop(movable, true);
    }
    let is_p = |o: &Operand| matches!(o, Operand::Reg(r) if ctx.reg(*r) == p);
    for (j, inst) in insts.iter().enumerate().skip(at + 1) {
        let names = ctx.touches(inst, d);
        let ops = match &inst.kind {
            InstKind::Call { frame, .. } => {
                if names {
                    return stop(movable, true);
                }
                if ctx.reg(*frame) < p {
                    // The frame covers the register
                    return stop(movable, false);
                }
                continue;
            }
            InstKind::Plain(ops) => ops,
        };
        // It may read the register without naming it (`ArrInsert`'s operands after the first)
        if unnamed_after(inst).is_some() {
            return stop(movable, true);
        }
        let Some(how) = named_use(inst) else {
            // Its operands may be in a row; one that is not known may use registers it does not
            // name
            if names || !keeps_fields(inst) {
                return stop(movable, true);
            }
            continue;
        };
        let first = usize::from(how == Use::WritesFirst);
        let overwrites = first == 1 && is_p(&ops[0]);
        if overwrites && !writes_without_reading_first(inst) {
            return stop(movable, true);
        }
        movable.extend(
            (first..ops.len())
                .filter(|&k| is_p(&ops[k]))
                .map(|k| (j, k)),
        );
        if overwrites {
            return stop(movable, false);
        }
    }
    let term = &f.blocks[b].term;
    let mut named = Vec::new();
    term.each_reg(|r| {
        if ctx.reg(r) == p {
            named.push(r);
        }
    });
    if named.iter().any(|&r| !term_reads(term, r).1) {
        return stop(movable, true);
    }
    let mut after: Vec<(usize, usize)> = Vec::new();
    term.each_target(|t| after.push((t as usize, 0)));
    after.extend(around.flow.handlers[b].iter().map(|&h| (h as usize, 0)));
    let in_place = read_later(
        f,
        ctx,
        &around.flow,
        &around.gone,
        &mut around.marks,
        &after,
        d,
        &[],
    );
    Uses {
        movable,
        term: !named.is_empty(),
        in_place,
    }
}

/// Whether an instruction may write the register `p` of `r`, which only the instructions naming
/// it and the frames of calls write ([`followed`]).
fn may_write(ctx: &Ctx, inst: &Inst, r: Reg) -> bool {
    let p = ctx.reg(r);
    match &inst.kind {
        InstKind::Call { dst, frame, .. } => {
            dst.is_some_and(|d| ctx.reg(d) == p)
                || matches!(r, Reg::Temp(_)) && ctx.reg(*frame) <= p
        }
        InstKind::Plain(_) if named_use(inst).is_some() || keeps_fields(inst) => {
            written(ctx, inst).is_some_and(|(from, to)| (from..=to).contains(&p))
        }
        InstKind::Plain(_) => true,
    }
}

/// Whether the rule may look after the register a read writes: that of a stable variable
/// ([`Ctx::stable`]), or of a temporary on the stack (which owns nothing: the value is borrowed)
/// that no reference and no handler names.
fn followed(f: &Function, ctx: &Ctx, flow: &Flow, d: Reg) -> bool {
    match d {
        Reg::Temp(t) => {
            let temp = &f.temps[t as usize];
            temp.slot.is_some()
                && matches!(temp.kind, TempKind::Value | TempKind::Inlined)
                && !flow.referenced[t as usize]
                && !flow.pinned[t as usize]
        }
        _ => ctx.stable(d),
    }
}

/// The registers added to hold values, each with the first instruction of the block it is taken
/// from (`None`: free in the whole block).
#[derive(Default)]
struct Added {
    regs: Vec<(Reg, Option<usize>)>,
}

impl Added {
    /// A register for a value living from the instruction `from` to `to`, asked for in the order
    /// of `from` going back. `None` if one more would take the function's registers past 8 bits.
    fn take(&mut self, f: &mut Function, from: usize, to: usize) -> Option<Reg> {
        if let Some(r) = self
            .regs
            .iter_mut()
            .find(|r| r.1.is_none_or(|taken| to < taken))
        {
            r.1 = Some(from);
            return Some(r.0);
        }
        if registers(f) >= 256 {
            return None;
        }
        // Not counted nor let go of whatever it holds, as the integer it is said to be
        f.temps.push(Temp {
            ty: Some(Ty::Int64),
            kind: TempKind::Value,
            slot: None,
        });
        let r = Reg::Temp(f.temps.len() as u32 - 1);
        self.regs.push((r, Some(from)));
        Some(r)
    }
}

/// What becomes of the instructions of a block.
struct Plan {
    /// Per instruction: the operands to change, with their new registers.
    renames: Vec<Vec<(usize, Reg)>>,
    /// The registers (codegen's) the terminator reads to change, with their new ones.
    term: Vec<(u32, Reg)>,
    /// The later reads: gone (`None`), or a `Move` from the holder.
    replaced: Vec<Option<Option<Reg>>>,
    /// The first reads that write a register added for the value, and whether their own needs it
    /// too.
    held: Vec<Option<(Reg, bool)>>,
}

impl Plan {
    /// Has the uses `u` of the value in the register `p` read `r` instead.
    fn rename(&mut self, u: &Uses, p: u32, r: Reg) {
        for &(j, k) in &u.movable {
            self.renames[j].push((k, r));
        }
        if u.term {
            self.term.push((p, r));
        }
    }
}

/// Rule 17 on `f` (after the other rules, whose registers it takes as they are).
pub(super) fn repeated_reads(f: &mut Function, ctx: &Ctx) {
    let mut around = None;
    let mut added = Added::default();
    for b in 0..f.blocks.len() {
        let mut groups = groups(ctx, &f.blocks[b].insts);
        if groups.iter().all(|g| g.len() < 2) {
            continue;
        }
        let around = around.get_or_insert_with(|| Around {
            flow: Flow::of(f, ctx),
            marks: Marks::new(f.blocks.len()),
            gone: f
                .blocks
                .iter()
                .map(|b| vec![false; b.insts.len()])
                .collect(),
        });
        for r in &mut added.regs {
            r.1 = None;
        }
        let n = f.blocks[b].insts.len();
        let mut plan = Plan {
            renames: vec![Vec::new(); n],
            term: Vec::new(),
            replaced: vec![None; n],
            held: vec![None; n],
        };
        // The fields of an instance before the instance itself, which their later reads then no
        // longer use
        let mut any = false;
        while let Some(group) = groups.pop() {
            any |= group.len() > 1 && hold(f, ctx, around, &mut added, &mut plan, b, &group);
        }
        if any {
            apply(f, ctx, b, plan);
            around.gone[b] = vec![false; f.blocks[b].insts.len()];
        }
    }
}

/// Plans the reads of `group` in the block `b`: one read, its value in one register. Returns
/// whether it did.
fn hold(
    f: &mut Function,
    ctx: &Ctx,
    around: &mut Around,
    added: &mut Added,
    plan: &mut Plan,
    b: usize,
    group: &Group,
) -> bool {
    let dest = |f: &Function, at: usize| {
        field_read(&f.blocks[b].insts[at])
            .expect("a group holds field reads")
            .0
    };
    let mut reads = Vec::with_capacity(group.len());
    for &at in group {
        let d = dest(f, at);
        if !followed(f, ctx, &around.flow, d) {
            return false;
        }
        let mut u = uses(f, ctx, around, b, at, d);
        // A read that goes uses its instance no more
        u.movable.retain(|&(j, _)| plan.replaced[j].is_none());
        reads.push((at, d, u));
    }
    let (first, d0, _) = reads[0];
    let p0 = ctx.reg(d0);
    // The last instruction that needs the value of a read elsewhere than in its own register
    let n = f.blocks[b].insts.len();
    let last_use = |(at, _, u): &(usize, Reg, Uses)| match u.movable.last() {
        _ if u.term => n,
        Some(m) => m.0,
        None => *at,
    };
    // In the register of the first read: a later read into the same register changes nothing
    let end = reads[1..]
        .iter()
        .map(|r| if ctx.reg(r.1) == p0 { r.0 } else { last_use(r) })
        .max()
        .expect("a group of two reads or more");
    let kept = f.blocks[b].insts[first + 1..end]
        .iter()
        .enumerate()
        .all(|(k, i)| group.binary_search(&(first + 1 + k)).is_ok() || !may_write(ctx, i, d0));
    if kept {
        for (at, d, u) in &reads[1..] {
            if ctx.reg(*d) == p0 {
                plan.replaced[*at] = Some(None);
                continue;
            }
            plan.replaced[*at] = Some(u.in_place.then_some(d0));
            plan.rename(u, ctx.reg(*d), d0);
        }
        return true;
    }
    // In a register of its own: as many instructions as before at most
    if reads.iter().all(|r| r.2.in_place) {
        return false;
    }
    let end = reads
        .iter()
        .map(last_use)
        .max()
        .expect("a group of two reads or more");
    let Some(h) = added.take(f, first, end) else {
        return false;
    };
    plan.held[first] = Some((h, reads[0].2.in_place));
    for (at, d, u) in &reads {
        if *at != first {
            plan.replaced[*at] = Some(u.in_place.then_some(h));
        }
        plan.rename(u, ctx.reg(*d), h);
    }
    true
}

/// Changes the block `b` as planned.
fn apply(f: &mut Function, ctx: &Ctx, b: usize, plan: Plan) {
    let block = &mut f.blocks[b];
    let mut out = Vec::with_capacity(block.insts.len());
    for (i, mut inst) in std::mem::take(&mut block.insts).into_iter().enumerate() {
        let line = inst.line;
        let copy = |d: Reg, x: Reg| Inst {
            op: op::MOVE,
            kind: InstKind::Plain(vec![Operand::Reg(d), Operand::Reg(x)]),
            line,
        };
        if let Some(from) = plan.replaced[i] {
            let (d, _, _) = field_read(&inst).expect("only field reads are replaced");
            out.extend(from.map(|x| copy(d, x)));
            continue;
        }
        if let InstKind::Plain(ops) = &mut inst.kind {
            for &(k, r) in &plan.renames[i] {
                ops[k] = Operand::Reg(r);
            }
        }
        if let Some((h, own_too)) = plan.held[i] {
            let (d, _, _) = field_read(&inst).expect("a field read holds the value");
            if let InstKind::Plain(ops) = &mut inst.kind {
                ops[0] = Operand::Reg(h);
            }
            out.push(inst);
            out.extend(own_too.then(|| copy(d, h)));
            continue;
        }
        out.push(inst);
    }
    block.insts = out;
    block.term.each_reg_mut(|r| {
        let p = ctx.reg(*r);
        if let Some((_, to)) = plan.term.iter().find(|t| t.0 == p) {
            *r = *to;
        }
    });
}
