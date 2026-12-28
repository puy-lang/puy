//! Calling directly the virtual methods with one possible callee (`docs/design/inlining.md`
//! 3.13).
//!
//! The program is compiled as a whole and a conversion between class types is checked, so the
//! receiver of a virtual call is an instance of its static class or of a descendant, and the
//! class of every instance is in the type section. When the tables of all those classes have the
//! same function in the entry called, the `CallVirtual` becomes a `CallMethod` of that function.
//! `CallMethod` checks `Self` in the same way (`docs/spec/objects.md` 14.3), so nothing the
//! program can tell changes, and codegen may inline the call ([`super::inline`]).
//!
//! An entry left abstract is passed over when the program cannot make an instance of its class
//! ([`Made`]): a base class with abstract methods and one implementation is called directly.

use std::collections::{HashMap, HashSet};

use super::{Function, Inst, InstKind, Module, Operand};
use crate::bytecode::op;
use crate::sema::types::{Ty, TypeId, TypeKind, TypeTable, VmtEntry};

/// Turns the virtual calls of `m` with one possible callee into direct ones. `in_section` tells
/// the classes codegen puts in the type section (by `TypeId`); the functions no entry reaches are
/// dropped already.
pub(super) fn call_directly(m: &mut Module, in_section: &[bool]) {
    let made = Made::new(m);
    let mut callees = Callees {
        types: &m.types,
        func_index: &m.func_index,
        below: classes_below(&m.types, in_section),
        made,
        known: HashMap::new(),
    };
    for f in &mut m.funcs {
        for b in 0..f.blocks.len() {
            for i in 0..f.blocks[b].insts.len() {
                let Some(g) = receiver(f, &f.blocks[b].insts[i])
                    .and_then(|(class, index)| callees.only(class, index))
                else {
                    continue;
                };
                let inst = &mut f.blocks[b].insts[i];
                inst.op = op::CALL_METHOD;
                if let InstKind::Call { callee, .. } = &mut inst.kind {
                    *callee = Operand::Func(g);
                }
            }
        }
    }
}

/// The static class of the receiver of a `CallVirtual` and the entry it calls. `None` for any
/// other instruction, and for a receiver of an interface type (`Equals` and `GetHashCode` of a
/// key), which may be of any class.
fn receiver(f: &Function, inst: &Inst) -> Option<(TypeId, u32)> {
    let (
        op::CALL_VIRTUAL,
        InstKind::Call {
            callee: Operand::Virtual { index, .. },
            args,
            ..
        },
    ) = (inst.op, &inst.kind)
    else {
        return None;
    };
    match f.reg_type(*args.first()?)? {
        Ty::Class(c) => Some((c, *index)),
        _ => None,
    }
}

/// For each class, the classes of the type section that are it or descend from it. The built-in
/// classes are always in the section (the VM makes instances of the exceptions by itself).
fn classes_below(types: &TypeTable, in_section: &[bool]) -> HashMap<TypeId, Vec<TypeId>> {
    let mut below: HashMap<TypeId, Vec<TypeId>> = HashMap::new();
    for (k, kept) in in_section.iter().enumerate() {
        let id = TypeId(k as u32);
        if !(*kept || TypeTable::is_builtin(id))
            || !matches!(types.get(id).kind, TypeKind::Class { .. })
        {
            continue;
        }
        let ancestors = std::iter::successors(Some(id), |c| types.parent(*c));
        for c in ancestors {
            below.entry(c).or_default().push(id);
        }
    }
    below
}

/// The functions virtual calls can call.
struct Callees<'m> {
    types: &'m TypeTable,
    func_index: &'m [u32],
    below: HashMap<TypeId, Vec<TypeId>>,
    made: Made,
    /// The answers of [`Callees::only`].
    known: HashMap<(TypeId, u32), Option<u32>>,
}

impl Callees<'_> {
    /// The one function the entry `index` holds in the tables of `class` and its descendants.
    fn only(&mut self, class: TypeId, index: u32) -> Option<u32> {
        if let Some(known) = self.known.get(&(class, index)) {
            return *known;
        }
        let only = self.find(class, index);
        self.known.insert((class, index), only);
        only
    }

    fn find(&self, class: TypeId, index: u32) -> Option<u32> {
        let mut only = None;
        for &c in self.below.get(&class)? {
            match self.types.class_vmt(c).get(index as usize)? {
                VmtEntry::Func(r) => {
                    let f = self.func_index[r.0 as usize];
                    if *only.get_or_insert(f) != f {
                        return None;
                    }
                }
                VmtEntry::Abstract if !self.made.may_be_made(c) => {}
                // `EAbstractError`, or a body the VM has, which `CallMethod` cannot name
                VmtEntry::Abstract | VmtEntry::Builtin(_) => return None,
            }
        }
        only
    }
}

/// Which classes with abstract methods the program may make an instance of. The analysis lets no
/// such class be created by its name (E0742), so it takes a class reference
/// (`docs/spec/objects.md` 3.1): the class as a value, or one the VM computes from another.
struct Made {
    /// The classes used as values or created by name.
    named: HashSet<TypeId>,
    /// A class reference may be to any class: the program reads the parent of a class or takes
    /// a class from the type information.
    any: bool,
}

impl Made {
    fn new(m: &Module) -> Self {
        let mut made = Made {
            named: HashSet::new(),
            any: false,
        };
        // The exceptions the VM makes for itself and for the extensions
        let raised = m.ext_units.iter().flat_map(|u| &u.exceptions);
        made.named
            .extend(raised.chain(&m.raised).filter_map(|t| t.type_id()));
        let insts = m
            .funcs
            .iter()
            .flat_map(|f| &f.blocks)
            .flat_map(|b| &b.insts);
        for inst in insts {
            let InstKind::Plain(ops) = &inst.kind else {
                continue;
            };
            if inst.op == op::INTRINSIC
                && let Some(Operand::Imm(id)) = ops.last()
            {
                made.any |= op::intr::computes_class_ref(*id as u8);
            }
            for o in ops {
                match o {
                    Operand::ClassRef(t) => made.named.extend(t.type_id()),
                    Operand::Type(t) if inst.op == op::NEW => made.named.extend(t.type_id()),
                    _ => {}
                }
            }
        }
        made
    }

    fn may_be_made(&self, class: TypeId) -> bool {
        self.any || self.named.contains(&class)
    }
}
