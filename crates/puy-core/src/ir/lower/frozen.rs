//! `TShared<T>` (`docs/spec/isolates.md` chapter 5, `docs/spec/bytecode.md` 2.26): `S.Value`
//! and the field and element reads after it, lowered to a path through the frozen value that
//! copies nothing on the way (`FrozenRoot`, `FrozenElem`, `FrozenEnter`), then the one read of
//! what the path reaches (`FrozenGet`, `FrozenAgg`, `FrozenLen`); and the making of one
//! (`SharedCreate`).

use std::collections::HashMap;

use super::*;

/// A path through a frozen value: `S.Value` (the expression of its field `FRoot`) and the field
/// and element reads after it, from the root.
pub(super) struct FrozenPath<'e> {
    root: &'e Expr,
    /// `TShared<T>` (the record whose field the root is).
    shared: Ty,
    /// The type of `S.Value`.
    value: Ty,
    steps: Vec<&'e Expr>,
}

/// The path through a frozen value `e` reads, when it is `S.Value` or a field or element read of
/// one (`None` for any other expression).
pub(super) fn frozen_path(e: &Expr) -> Option<FrozenPath<'_>> {
    let mut steps = Vec::new();
    let mut x = e;
    loop {
        if x.value.is_some() {
            return None;
        }
        match &x.kind {
            ExprKind::Field { base, .. } | ExprKind::Elem { base, .. } => {
                steps.push(x);
                x = base;
            }
            ExprKind::Builtin {
                func: Builtin::SharedValue,
                args,
            } => {
                let root = args.first()?;
                let ExprKind::Field { base, .. } = &root.kind else {
                    return None;
                };
                steps.reverse();
                return Some(FrozenPath {
                    root,
                    shared: base.ty,
                    value: x.ty,
                    steps,
                });
            }
            _ => return None,
        }
    }
}

/// The path of `S.Value` alone (the built-in `SharedValue` of `args`, of type `ty`): the whole
/// value.
pub(super) fn frozen_path_of_value(args: &[Expr], ty: Ty) -> FrozenPath<'_> {
    let root = &args[0];
    let ExprKind::Field { base, .. } = &root.kind else {
        unreachable!("sema makes `SharedValue` of the field `FRoot`")
    };
    FrozenPath {
        root,
        shared: base.ty,
        value: ty,
        steps: Vec::new(),
    }
}

/// Where a path's cursor is ([`FuncLower::frozen_walk`]): at the slot holding the value reached
/// (a scalar, or a reference to a string, an array or a boxed record), or inside a record or
/// static array laid out flat there.
#[derive(Clone, Copy, PartialEq, Eq)]
enum At {
    Slot,
    Inside,
}

/// A cursor through a frozen value and what is still to add to its position: a constant, and
/// index registers times their strides.
struct Cursor {
    cur: Reg,
    off: u32,
    terms: Vec<(Reg, u32)>,
    at: At,
}

impl FuncLower<'_, '_> {
    /// Reads the value at the end of the path `p` (of type `ty`) into `dst`, which owns it: a
    /// scalar as it is, a string borrowed, anything else copied.
    pub(super) fn frozen_read(&mut self, p: &FrozenPath<'_>, ty: Ty, dst: Reg) {
        let mut c = self.frozen_walk(p, None);
        match c.at {
            At::Inside => {
                self.frozen_fold(&mut c, true);
                self.plain(
                    op::FROZEN_AGG,
                    vec![
                        Operand::Reg(dst),
                        Operand::Reg(c.cur),
                        Operand::Reg(cursor_next(c.cur)),
                        Operand::Type(ty),
                    ],
                );
            }
            At::Slot => {
                let k = self.frozen_fold(&mut c, false);
                let rest = vec![
                    Operand::Reg(c.cur),
                    Operand::Reg(cursor_next(c.cur)),
                    Operand::Imm(i64::from(k)),
                ];
                self.get_value(ty, true, (op::FROZEN_GET, op::FROZEN_GET_REF), dst, rest);
            }
        }
    }

    /// Reads the record at the end of the path `p` into the registers `dst` of an expanded
    /// record, slot by slot (counted), as `hop_spread` reads a flat place.
    pub(super) fn frozen_spread(&mut self, p: &FrozenPath<'_>, dst: &[(Reg, Ty)]) {
        let mut c = self.frozen_walk(p, None);
        self.frozen_inside(&mut c);
        self.frozen_fold(&mut c, true);
        for (k, (r, ty)) in dst.iter().enumerate() {
            let rest = vec![
                Operand::Reg(c.cur),
                Operand::Reg(cursor_next(c.cur)),
                Operand::Imm(k as i64),
            ];
            self.get_value(*ty, true, (op::FROZEN_GET, op::FROZEN_GET_REF), *r, rest);
        }
    }

    /// `Length` (or `High`, one less) of the string or dynamic array at the end of the path `p`,
    /// read without copying it (`FrozenLen`). The path is followed on the line of its expression
    /// at `span`, as [`FuncLower::borrowed_value`] reads one.
    pub(super) fn frozen_len(&mut self, p: &FrozenPath<'_>, span: TextRange, high: bool, dst: Reg) {
        let old = self.set_line(span);
        let mut c = self.frozen_walk(p, None);
        debug_assert!(c.at == At::Slot, "a string or an array is held in its slot");
        let k = self.frozen_fold(&mut c, false);
        self.line = old;
        self.plain(
            op::FROZEN_LEN,
            vec![
                Operand::Reg(dst),
                Operand::Reg(c.cur),
                Operand::Reg(cursor_next(c.cur)),
                Operand::Imm(i64::from(k)),
            ],
        );
        if high {
            self.op_imm(op::ADD_INT_I, dst, dst, -1);
        }
    }

    /// The cursor at the end of the path `p`: the root's frozen value (a register keeping it,
    /// counted when an index may run code that could change the variable holding it), then each
    /// step. Indices are evaluated and checked in order, as a read of the same path through a
    /// value checks them.
    fn frozen_walk(&mut self, p: &FrozenPath<'_>, held: Option<Reg>) -> Cursor {
        let code = p.steps.iter().map(|s| self.code_run_by_index(s)).max();
        let code = code.unwrap_or(Runs::Nothing);
        let root = if let Some(r) = held {
            r
        } else if code != Runs::Nothing {
            self.copy_before(p.root, code)
        } else {
            self.borrowed_value(p.root)
        };
        let cur = self.alloc_borrow(Ty::Int64);
        let cur1 = self.alloc_borrow(Ty::Int64);
        debug_assert_eq!(cursor_next(cur), cur1);
        self.plain(
            op::FROZEN_ROOT,
            vec![
                Operand::Reg(cur),
                Operand::Reg(cur1),
                Operand::Reg(root),
                Operand::Type(p.shared),
            ],
        );
        let mut c = Cursor {
            cur,
            off: 0,
            terms: Vec::new(),
            at: At::Slot,
        };
        let mut sty = p.value;
        for s in &p.steps {
            match &s.kind {
                ExprKind::Field { index, .. } => {
                    self.frozen_inside(&mut c);
                    c.off += self.program.types.field_offset(sty, *index);
                }
                ExprKind::Elem { index, .. } if sty.is_dyn_indexed() => {
                    let pos = self.frozen_fold(&mut c, true);
                    debug_assert_eq!(pos, 0);
                    let i = self.alloc_borrow(Ty::Int64);
                    self.expr(index, i);
                    let old = self.set_line(s.span);
                    self.plain(
                        op::FROZEN_ELEM,
                        vec![
                            Operand::Reg(c.cur),
                            Operand::Reg(cursor_next(c.cur)),
                            Operand::Reg(c.cur),
                            Operand::Reg(i),
                        ],
                    );
                    self.line = old;
                }
                ExprKind::Elem { index, .. } => {
                    self.frozen_inside(&mut c);
                    let (i, check) = self.elem_idx(sty, index, s.span);
                    if let (Idx::Reg(r), Some(chk)) = (i, &check) {
                        self.chk_index(r, chk);
                    }
                    let types = &self.program.types;
                    let w = types.elem_of(sty).map_or(1, |e| types.slot_width(e));
                    match i {
                        Idx::Const(v) => c.off += v as u32 * w,
                        Idx::Reg(r) => c.terms.push((r, w)),
                    }
                }
                _ => unreachable!("a step is a field or an element"),
            }
            sty = s.ty;
            // A record or static array laid out flat stays in its container's slots; any other
            // value is held in one slot
            c.at = if self.is_flat(sty) {
                At::Inside
            } else {
                At::Slot
            };
        }
        c
    }

    /// The start of `for X in P` over the dynamic array at the end of the path `p`: the frozen
    /// value counted into the loop's hidden variable `c`, which keeps it for the loop; the cursor
    /// at the array's slot kept in registers of their own; its length in `len`.
    pub(super) fn for_in_frozen(&mut self, f: &ForIn, p: &FrozenPath<'_>, c: Reg, len: Reg) {
        self.expr_into_var(p.root, c);
        let mut cur = self.frozen_walk(p, Some(c));
        debug_assert!(cur.at == At::Slot, "an array is held in its slot");
        self.frozen_fold(&mut cur, true);
        let pos = self.alloc_kind_owning(Ty::Int64, TempKind::State);
        let container = self.alloc_kind_owning(Ty::Int64, TempKind::State);
        self.op2(op::MOVE, pos, cur.cur);
        self.op2(op::MOVE, container, cursor_next(cur.cur));
        self.plain(
            op::FROZEN_LEN,
            vec![
                Operand::Reg(len),
                Operand::Reg(cur.cur),
                Operand::Reg(cursor_next(cur.cur)),
                Operand::Imm(0),
            ],
        );
        self.frozen_loops.push((f.coll_var, pos, container));
    }

    /// The element `i` of the array of a `for..in` over a frozen value ([`Self::for_in_frozen`])
    /// into `dst`.
    pub(super) fn frozen_loop_elem(
        &mut self,
        f: &ForIn,
        pos: Reg,
        container: Reg,
        i: Reg,
        dst: Reg,
    ) {
        let cur = self.alloc_borrow(Ty::Int64);
        let cur1 = self.alloc_borrow(Ty::Int64);
        self.op2(op::MOVE, cur1, container);
        self.plain(
            op::FROZEN_ELEM,
            vec![
                Operand::Reg(cur),
                Operand::Reg(cur1),
                Operand::Reg(pos),
                Operand::Reg(i),
            ],
        );
        if self.is_flat(f.elem) {
            self.plain(
                op::FROZEN_AGG,
                vec![
                    Operand::Reg(dst),
                    Operand::Reg(cur),
                    Operand::Reg(cur1),
                    Operand::Type(f.elem),
                ],
            );
        } else {
            let rest = vec![Operand::Reg(cur), Operand::Reg(cur1), Operand::Imm(0)];
            self.get_value(
                f.elem,
                true,
                (op::FROZEN_GET, op::FROZEN_GET_REF),
                dst,
                rest,
            );
        }
    }

    /// Moves the cursor `c` into the record or static array it reaches, when that is held in
    /// its slot (a box: the root's value, or one not laid out flat), with `FrozenEnter`.
    fn frozen_inside(&mut self, c: &mut Cursor) {
        if c.at == At::Inside {
            return;
        }
        self.frozen_fold(c, true);
        let cur = c.cur;
        self.intrinsic(op::intr::FROZEN_ENTER, &[cur, cur, cursor_next(cur)]);
        c.at = At::Inside;
    }

    /// Adds what is pending to the cursor's position: everything with `all`, else the index
    /// registers and a constant past what an immediate holds; the constant left is returned
    /// (the slot number of `FrozenGet` / `FrozenLen`).
    fn frozen_fold(&mut self, c: &mut Cursor, all: bool) -> u32 {
        let keep = if all || c.off > u32::from(u8::MAX) {
            0
        } else {
            c.off
        };
        let add = c.off - keep;
        if !c.terms.is_empty() || add != 0 {
            let terms = std::mem::take(&mut c.terms);
            self.add_terms(c.cur, &terms, add);
        }
        c.off = 0;
        keep
    }

    /// `SharedCreate(X)` into `dst` (`I185`). With `owned`, `X` is a temporary value whose
    /// reference the frozen value takes over (its contents move when nothing else refers to
    /// them; `docs/spec/isolates.md` 3.2, 5.2): it is made in a temporary that nothing reads
    /// after. Otherwise `X` is only read.
    pub(super) fn shared_create(&mut self, x: &Expr, owned: bool, dst: Reg) {
        let t = if owned {
            let t = self.alloc(x.ty);
            self.expr(x, t);
            t
        } else {
            self.borrowed_value(x)
        };
        let v = self.alloc_arg(Some(x.ty));
        let flags = self.alloc_arg(Some(Ty::Int64));
        self.op2(op::MOVE, v, t);
        let kind = i64::from(self.program.types.slot_kind(x.ty));
        self.load_int(flags, if owned { kind | SHARED_OWNED } else { kind });
        self.intrinsic(op::intr::SHARED_CREATE, &[dst, v, flags]);
    }

    /// The argument of a call of `TShared<T>.Create` when it is a temporary value (a call's
    /// result, a concatenation, an array constructor, a slice), whose contents the frozen value
    /// takes over (`docs/spec/isolates.md` 5.2); `None` for any other call, and for a variable
    /// or a part of one, which `Create` copies.
    pub(super) fn shared_create_temp<'e>(
        &self,
        routine: RoutineId,
        args: &'e [CallArg],
    ) -> Option<&'e Expr> {
        // `Puy.Isolates.TShared<…>.Create`
        let full = &self.ml.func_names[routine.0 as usize];
        if !(full.starts_with("Puy.Isolates.TShared<") && full.ends_with(">.Create")) {
            return None;
        }
        let [CallArg::Value(x)] = args else {
            return None;
        };
        is_handed_over(x).then_some(x)
    }

    /// `Ch.Send(X)` of a `TChannel<T>` when `X` is a temporary value whose contents can move
    /// (`docs/spec/isolates.md` 3.2): the call of `SendOwned`, which takes the value over, with a
    /// reference to the temporary variable holding `X`. `None` for any other call, for a
    /// variable or a part of one, and for a type that can hold an object: the moment its
    /// destructor runs would change. A call through `ISender<T>` is not known to be a channel's.
    pub(super) fn send_owned_call(
        &self,
        routine: RoutineId,
        args: &[CallArg],
    ) -> Option<(RoutineId, Vec<CallArg>)> {
        let owned = *self.ml.send_owned.get(&routine)?;
        let [this, CallArg::Value(x)] = args else {
            return None;
        };
        if !is_handed_over(x) || !self.contents_move(x.ty) {
            return None;
        }
        let args = vec![this.clone(), CallArg::Temp(x.clone())];
        Some((owned, args))
    }

    /// `ChannelHeld(A[0])` into `dst` (`I221`; `docs/spec/bytecode.md` 2.26): a record or static
    /// array laid out flat in the array is read into a new block the isolate's limit does not
    /// refuse; any other element is read as usual, which allocates nothing.
    pub(super) fn channel_held(&mut self, x: &Expr, dst: Reg) {
        let ExprKind::Elem { base, .. } = &x.kind else {
            unreachable!("`Puy.Isolates` reads the first element of an array");
        };
        if !self.is_flat(x.ty) {
            return self.expr(x, dst);
        }
        let array = self.alloc_arg(Some(base.ty));
        let ty = self.alloc_arg(Some(Ty::Integer));
        self.borrowed_into(base, array);
        self.op_table(op::LOAD_INT, ty, Operand::Type(x.ty));
        self.intrinsic(op::intr::CHANNEL_HELD, &[dst, array, ty]);
    }

    /// Whether a value of `ty` can hold a string or a dynamic array, whose contents move between
    /// isolates, and no object.
    fn contents_move(&self, ty: Ty) -> bool {
        let types = &self.program.types;
        fn has_contents(types: &TypeTable, ty: Ty) -> bool {
            match ty {
                Ty::String | Ty::Utf8String | Ty::DynArray(_) => true,
                Ty::Record(_) => types.fields(ty).iter().any(|f| has_contents(types, f.ty)),
                Ty::Array(_) => types.elem_of(ty).is_some_and(|e| has_contents(types, e)),
                _ => false,
            }
        }
        !types.holds_object(ty) && has_contents(types, ty)
    }

    /// `TShared<T>.Create(X)` of the temporary value `X` into `dst`: the frozen value takes `X`
    /// over, and becomes the field `FRoot` of a new `TShared<T>` (of type `ty`).
    pub(super) fn shared_create_record(&mut self, x: &Expr, ty: Ty, dst: Reg) {
        let f = self.alloc(Ty::Frozen);
        self.shared_create(x, true, f);
        let slot = self
            .program
            .types
            .fields(ty)
            .iter()
            .position(|fd| fd.ty == Ty::Frozen)
            .map(|i| self.program.types.field_offset(ty, i as u32))
            .expect("`TShared<T>` has its field `FRoot`");
        let r = self.alloc(ty);
        self.op_table(op::UNIQUE, r, Operand::Type(ty));
        self.plain(
            op::FIELD_SET_REF,
            vec![
                Operand::Reg(r),
                Operand::Imm(i64::from(slot)),
                Operand::Reg(f),
            ],
        );
        self.move_value(ty, dst, r);
    }
}

impl FuncLower<'_, '_> {
    /// How `FrozenLookup` compares keys of `ty` in the frozen value (`IsFrozenKey`;
    /// `docs/spec/bytecode.md` 2.26): a value of one slot whose key equality is `EqInt` or
    /// `EqStr` (instruction 237), or a record laid out flat whose fields are such values or such
    /// records, with no `Equal` of its own (238). `None` for any other type, whose keys the
    /// standard library compares with `KeyEquals`.
    pub(super) fn frozen_key(&self, ty: Ty) -> Option<u16> {
        let types = &self.program.types;
        if matches!(types.key_kind(ty), KeyKind::Int | KeyKind::Str) {
            return Some(op::FROZEN_LOOKUP);
        }
        fn plain_record(types: &TypeTable, ty: Ty) -> bool {
            let Ty::Record(id) = ty else {
                return false;
            };
            !types.record_declares_equal(id)
                && types.flat_width(ty).is_some()
                && types.fields(ty).iter().all(|f| {
                    matches!(types.key_kind(f.ty), KeyKind::Int | KeyKind::Str)
                        || plain_record(types, f.ty)
                })
        }
        plain_record(types, types.root(ty)).then_some(op::FROZEN_LOOKUP_AGG)
    }

    /// `FrozenFind(Table, Hash, Start)` (`docs/spec/bytecode.md` 2.26): the frozen value (read
    /// without counting: the instruction runs no Pascal code), the hash and the start in
    /// consecutive registers, then instruction 231.
    pub(super) fn frozen_find(&mut self, args: &[Expr], dst: Reg) {
        let regs: Vec<Reg> = args.iter().map(|e| self.alloc_arg(Some(e.ty))).collect();
        for (e, r) in args.iter().zip(&regs) {
            self.borrowed_into(e, *r);
        }
        let mut operands = vec![Operand::Reg(dst)];
        operands.extend(regs.iter().map(|r| Operand::Reg(*r)));
        self.plain(op::FROZEN_FIND, operands);
    }

    /// `FrozenLookup(Table, Hash, Key)` (`docs/spec/bytecode.md` 2.26): the frozen value, the
    /// hash and the key in consecutive registers, then the instruction [`Self::frozen_key`]
    /// chooses; for another key, `FrozenFind` from the start (the keys are not compared).
    pub(super) fn frozen_lookup(&mut self, args: &[Expr], dst: Reg) {
        let regs: Vec<Reg> = args.iter().map(|e| self.alloc_arg(Some(e.ty))).collect();
        let opc = self.frozen_key(args[2].ty);
        for (e, r) in args.iter().zip(&regs).take(2) {
            self.borrowed_into(e, *r);
        }
        match opc {
            Some(_) => self.borrowed_into(&args[2], regs[2]),
            None => self.load_int(regs[2], -1),
        }
        let mut operands = vec![Operand::Reg(dst)];
        operands.extend(regs.iter().map(|r| Operand::Reg(*r)));
        self.plain(opc.unwrap_or(op::FROZEN_FIND), operands);
    }
}

/// Whether `x`, given to a place that passes values between isolates, is a temporary value (a
/// call's result, a concatenation, an array constructor, a slice, a record constructor), whose
/// reference that place takes over (`docs/spec/isolates.md` 3.2, 5.2).
fn is_handed_over(x: &Expr) -> bool {
    x.value.is_none()
        && matches!(
            x.kind,
            ExprKind::Call { .. }
                | ExprKind::Binary { .. }
                | ExprKind::ArrayCtor(_)
                | ExprKind::Slice { .. }
                | ExprKind::RecordNew { .. }
        )
}

/// The method `SendOwned` for each method `Send` of the instantiations of `TChannel<T>`, found by
/// their full names (`Puy.Isolates.TChannel<…>.Send`). `Send` calls it, so it is in the module
/// whenever `Send` is.
pub(super) fn send_owned_routines(names: &[String]) -> HashMap<RoutineId, RoutineId> {
    let methods = |method: &'static str| {
        names.iter().enumerate().filter_map(move |(i, name)| {
            let class = name.strip_suffix(method)?;
            (class.starts_with("Puy.Isolates.TChannel<") && class.ends_with('>'))
                .then_some((class, RoutineId(i as u32)))
        })
    };
    let owned: HashMap<&str, RoutineId> = methods(".SendOwned").collect();
    methods(".Send")
        .filter_map(|(class, send)| Some((send, *owned.get(class)?)))
        .collect()
}

/// The bit of the flags of `SharedCreate` that hands the value's reference over.
const SHARED_OWNED: i64 = 0x100;
