//! The types that can be passed between isolates (`docs/spec/isolates.md` chapters 1 and 2,
//! `docs/design/isolates.md` 3.4): the rule on the structure of a type, the types the compiler
//! knows by their full names, the checks of the anonymous methods converted to `TIsolateProc` /
//! `TIsolateFunc<T>`, of the type arguments of `TShared<T>` and the frozen collections, and of the
//! fields of the exception classes (4.2).

use std::collections::HashMap;

use super::expr::err_expr;
use super::hir::{Expr, ExprKind, RoutineId, VarId};
use super::types::{Ty, TypeId, TypeKind, TypeTable};
use super::{Resolved, Sema};
use crate::diagnostics::{Code, Diagnostic, Stage};
use crate::source::{FileId, Span, TextRange};
use crate::syntax::ast;

/// The note of E0790 and E0794 on what can be passed.
const PASS_NOTE: &str = "values are copied to the new isolate; strings, numbers, records and arrays of them, `TShared<T>` and channels can be passed";
/// The label of the place in a generic definition where a value is passed (1.3).
const PASSED_HERE: &str = "passed to another isolate here";

/// The types of `Puy.Isolates` and `Puy.Collections` the compiler knows by their full names
/// (`docs/spec/isolates.md` 1.3, 2.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Known {
    IsolateProc,
    IsolateFunc,
    Shared,
    FrozenDictionary,
    FrozenSet,
    Channel,
}

/// The known type a type (an instantiation, or the definition) is.
pub fn known(types: &TypeTable, id: TypeId) -> Option<Known> {
    let def = types.instance_of(id).map_or(id, |i| i.def);
    let full = types.get(def).full_name.as_deref()?;
    let base = full.split('<').next().unwrap_or(full);
    Some(match base {
        "Puy.Isolates.TIsolateProc" => Known::IsolateProc,
        "Puy.Isolates.TIsolateFunc" => Known::IsolateFunc,
        "Puy.Isolates.TShared" => Known::Shared,
        "Puy.Isolates.TChannel" => Known::Channel,
        "Puy.Collections.TFrozenDictionary" => Known::FrozenDictionary,
        "Puy.Collections.TFrozenSet" => Known::FrozenSet,
        _ => return None,
    })
}

/// Whether a type is `TIsolateProc` or an instantiation of `TIsolateFunc<T>` (chapter 2).
pub fn is_isolate_proc(types: &TypeTable, ty: Ty) -> bool {
    matches!(ty, Ty::Callable(id)
        if matches!(known(types, id), Some(Known::IsolateProc | Known::IsolateFunc)))
}

/// Why a type cannot be passed between isolates (1.2): the path from the type checked to the
/// type that cannot be passed (`.Items[].Customer`; empty when it is the type itself), and that
/// type.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotTransferable {
    pub path: String,
    pub ty: Ty,
}

impl NotTransferable {
    fn under(mut self, step: &str) -> Self {
        self.path.insert_str(0, step);
        self
    }
}

/// Whether a value of `ty` can be passed between isolates (1.1). A type parameter passes: the
/// instantiations are checked (1.3).
pub fn transferable(types: &TypeTable, ty: Ty) -> Result<(), NotTransferable> {
    walk(types, ty, &mut Vec::new())
}

fn walk(types: &TypeTable, ty: Ty, seen: &mut Vec<TypeId>) -> Result<(), NotTransferable> {
    let ty = types.root(ty);
    let fail = || {
        Err(NotTransferable {
            path: String::new(),
            ty,
        })
    };
    match ty {
        // A frozen value is passed by counting its root (3.4)
        Ty::Frozen => Ok(()),
        Ty::Array(id) | Ty::DynArray(id) | Ty::OpenArray(id) => {
            let elem = match types.get(id).kind {
                TypeKind::Array { elem, .. } | TypeKind::DynArray { elem, .. } => elem,
                _ => return Ok(()),
            };
            walk(types, elem, seen).map_err(|e| e.under("[]"))
        }
        Ty::Record(id) => {
            if matches!(
                known(types, id),
                Some(Known::Shared | Known::FrozenDictionary | Known::FrozenSet)
            ) {
                return Ok(());
            }
            if types.is_tvalue(ty) {
                return fail();
            }
            // A type being checked again on the way: its other paths decide (1.1)
            if seen.contains(&id) {
                return Ok(());
            }
            seen.push(id);
            let mut result = Ok(());
            for f in types.fields(ty) {
                if let Err(e) = walk(types, f.ty, seen) {
                    result = Err(e.under(&format!(".{}", f.name)));
                    break;
                }
            }
            seen.pop();
            result
        }
        Ty::Class(id) => match known(types, id) {
            Some(Known::Channel) => {
                let Some(i) = types.instance_of(id) else {
                    return Ok(());
                };
                let name = types
                    .type_params(i.def)
                    .first()
                    .and_then(|p| types.get(*p).name.clone())
                    .unwrap_or_else(|| "T".into());
                match i.args.first() {
                    Some(a) => walk(types, *a, seen).map_err(|e| e.under(&format!("<{name}>"))),
                    None => Ok(()),
                }
            }
            _ if types.is_exception_class(id) => Ok(()),
            _ => fail(),
        },
        Ty::ShortInt
        | Ty::Byte
        | Ty::SmallInt
        | Ty::Word
        | Ty::Integer
        | Ty::Cardinal
        | Ty::Int64
        | Ty::UInt64
        | Ty::Boolean
        | Ty::Char
        | Ty::String
        | Ty::Utf8String
        | Ty::Single
        | Ty::Double
        | Ty::Currency
        | Ty::Enum(_)
        | Ty::Subrange(_)
        | Ty::Set(_)
        | Ty::BigSet(_)
        | Ty::TypeInfo
        | Ty::Param(_)
        | Ty::Error => Ok(()),
        Ty::Weak(id) => Err(NotTransferable {
            path: String::new(),
            ty: Ty::Class(id),
        }),
        Ty::ClassRef(_)
        | Ty::Intf(_)
        | Ty::Proc(_)
        | Ty::Callable(_)
        | Ty::Helper(_)
        | Ty::ValueRef
        | Ty::Distinct(_) => fail(),
    }
}

/// The first class a type holds, itself or in a field or element (E0795; 1.3): the path and
/// the class. The frozen values in it are references to other values and are not looked into.
pub fn contained_class(types: &TypeTable, ty: Ty) -> Option<NotTransferable> {
    find_class(types, ty, &mut Vec::new())
}

fn find_class(types: &TypeTable, ty: Ty, seen: &mut Vec<TypeId>) -> Option<NotTransferable> {
    let ty = types.root(ty);
    match ty {
        Ty::Class(_) | Ty::Weak(_) => Some(NotTransferable {
            path: String::new(),
            ty: types.strong(ty),
        }),
        Ty::Array(id) | Ty::DynArray(id) | Ty::OpenArray(id) => {
            let elem = match types.get(id).kind {
                TypeKind::Array { elem, .. } | TypeKind::DynArray { elem, .. } => elem,
                _ => return None,
            };
            find_class(types, elem, seen).map(|e| e.under("[]"))
        }
        Ty::Record(id) => {
            if known(types, id).is_some() || seen.contains(&id) {
                return None;
            }
            seen.push(id);
            let found = types.fields(ty).iter().find_map(|f| {
                find_class(types, f.ty, seen).map(|e| e.under(&format!(".{}", f.name)))
            });
            seen.pop();
            found
        }
        _ => None,
    }
}

/// Whether every field of an exception class, the inherited ones included, can be passed
/// between isolates (4.2): the class's mark in the type section (7.4).
pub fn transferable_exception(types: &TypeTable, id: TypeId) -> bool {
    types.is_exception_class(id)
        && types
            .class_fields(id)
            .iter()
            .all(|(_, f)| transferable(types, f.ty).is_ok())
}

/// What the analysis keeps for the checks made once the instantiations are made
/// ([`check_program`]).
#[derive(Debug, Default)]
pub(super) struct IsolateState {
    /// The anonymous methods converted to `TIsolateProc` / `TIsolateFunc<T>`, with the
    /// variables they capture (their own variables) and where each is first used.
    pub anons: HashMap<RoutineId, Vec<(VarId, TextRange)>>,
    /// The open instantiation each instantiation was made from by replacing its type parameters
    /// (`TShared<Integer>` from the `TShared<T>` written in `TBox<T>`): where a generic
    /// definition passes the value (1.3).
    pub made_from: HashMap<TypeId, TypeId>,
}

/// The result of [`transferable`] for each type checked by [`check_program`], made once each
/// (1.2).
type Cache = HashMap<Ty, Result<(), NotTransferable>>;

fn cached(types: &TypeTable, cache: &mut Cache, ty: Ty) -> Result<(), NotTransferable> {
    cache
        .entry(ty)
        .or_insert_with(|| transferable(types, ty))
        .clone()
}

/// The note on the path of a type that cannot be passed (E0790, E0794, W0028).
fn path_note(types: &TypeTable, checked: Ty, e: &NotTransferable) -> Option<String> {
    (!e.path.is_empty()).then(|| {
        format!(
            "`{}` is not transferable because of `{}` of type `{}`",
            types.name(checked),
            e.path,
            types.name(e.ty)
        )
    })
}

/// The parts of the finished analysis [`check_program`] reads.
pub(super) struct Program<'x> {
    pub types: &'x TypeTable,
    pub routines: &'x [super::RoutineInfo],
    pub inst: &'x super::instances::InstanceRoutines,
    pub isolate: &'x IsolateState,
    /// The file of each unit.
    pub unit_files: &'x [FileId],
}

/// The checks made once the bodies of the instantiations are made (`docs/spec/isolates.md`
/// 1.3, 2.3, 4.2): the captured variables of the anonymous methods passed to another isolate
/// (E0790, in the generic definitions by instantiation), the type arguments of the known types
/// (E0794, E0795), and the fields of the exception classes (W0028).
pub(super) fn check_program(p: &Program<'_>, diags: &mut Vec<Diagnostic>) {
    let mut cache = Cache::new();
    check_captures(p, &mut cache, diags);
    check_instances(p, &mut cache, diags);
    check_exceptions(p, &mut cache, diags);
}

impl Program<'_> {
    /// Where an instantiation was asked for, from the user's code, and the places in the generic
    /// definitions on the way, outermost first (1.3).
    pub(super) fn type_site(&self, id: TypeId) -> (Option<Span>, Vec<Span>) {
        let mut inner = Vec::new();
        let mut at = Some(id);
        let mut last = id;
        while let Some(t) = at {
            if let Some(open) = self.isolate.made_from.get(&t)
                && let Some(o) = self.types.instance_of(*open).and_then(|i| i.origin)
            {
                inner.push(o);
            }
            last = t;
            at = self.types.instance_of(t).and_then(|i| i.from);
        }
        inner.reverse();
        let origin = self
            .types
            .instance_of(id)
            .and_then(|i| i.origin)
            .or_else(|| {
                let r = self.inst.tfrom.get(&last)?;
                self.inst.rorigin.get(r).copied()
            });
        (origin, inner)
    }

    /// Where the instantiation a routine copied from a generic body belongs to was asked for,
    /// and the places in the generic definitions on the way.
    fn routine_site(&self, r: RoutineId) -> (Option<Span>, Vec<Span>) {
        if let Some(t) = self.inst.owner.get(&r) {
            return self.type_site(*t);
        }
        let origin = self
            .inst
            .rowner
            .get(&r)
            .and_then(|x| self.inst.rorigin.get(x))
            .copied();
        (origin, Vec::new())
    }
}

/// E0790 (2.3): a captured variable whose type cannot be passed. An anonymous method in a
/// generic body is checked in each copy, for the variables whose type holds a type parameter.
fn check_captures(p: &Program<'_>, cache: &mut Cache, diags: &mut Vec<Diagnostic>) {
    for (i, info) in p.routines.iter().enumerate() {
        let id = RoutineId(i as u32);
        let (src, copy) = match p.inst.source.get(&id) {
            Some(s) if p.isolate.anons.contains_key(s) => (*s, true),
            _ if p.isolate.anons.contains_key(&id) => (id, false),
            _ => continue,
        };
        let (Some(hir), Some(src_hir)) = (&info.hir, &p.routines[src.0 as usize].hir) else {
            continue;
        };
        let file = p.routines[src.0 as usize].file;
        for &(v, used) in &p.isolate.anons[&src] {
            let Some(var) = hir.vars.get(v.0 as usize) else {
                continue;
            };
            let declared = src_hir.vars[v.0 as usize].ty;
            if copy != p.types.has_param(declared) || p.types.has_param(var.ty) {
                continue;
            }
            let Err(e) = cached(p.types, cache, var.ty) else {
                continue;
            };
            let mut d = Diagnostic::error(
                Code::E(790),
                format!(
                    "captured variable `{}` of type `{}` cannot be passed to another isolate",
                    var.name,
                    p.types.name(var.ty)
                ),
                Stage::Sema,
            );
            if copy {
                // Without a place in the user's code, the place in the definition is the primary
                let (origin, inner) = p.routine_site(id);
                let here = Span::new(file, used);
                d = d.with_primary(origin.unwrap_or(here), "");
                for s in inner {
                    d = d.with_secondary(s, PASSED_HERE);
                }
                if origin.is_some() {
                    d = d.with_secondary(here, PASSED_HERE);
                }
            } else {
                d = d
                    .with_primary(Span::new(file, used), "")
                    .with_secondary(Span::new(file, var.span), "declared here");
            }
            if let Some(n) = path_note(p.types, var.ty, &e) {
                d = d.with_note(n);
            }
            diags.push(d.with_note(PASS_NOTE));
        }
    }
}

/// E0794 and E0795 (1.3): the type arguments of the instantiations of `TShared<T>`,
/// `TFrozenDictionary<K, V>`, `TFrozenSet<T>`, `TIsolateFunc<T>`, and of `TIsolateProc<T>` and
/// `TIsolateFunc<T, R>` (`TParallel`; chapter 17), once per instantiation.
fn check_instances(p: &Program<'_>, cache: &mut Cache, diags: &mut Vec<Diagnostic>) {
    for inst in &p.types.instances {
        let Some(k) = known(p.types, inst.id) else {
            continue;
        };
        if !matches!(
            k,
            Known::Shared
                | Known::FrozenDictionary
                | Known::FrozenSet
                | Known::IsolateFunc
                | Known::IsolateProc
        ) || inst.args.iter().any(|a| p.types.has_param(*a))
        {
            continue;
        }
        // A `TShared<…>` made inside a frozen dictionary or set (its table), whose own type
        // arguments are checked
        let mut from = inst.from;
        let mut inside_frozen = false;
        while let Some(t) = from {
            if matches!(
                known(p.types, t),
                Some(Known::FrozenDictionary | Known::FrozenSet)
            ) {
                inside_frozen = true;
                break;
            }
            from = p.types.instance_of(t).and_then(|i| i.from);
        }
        if inside_frozen {
            continue;
        }
        let def = p.types.get(inst.def).name.clone().unwrap_or_default();
        let frozen = !matches!(k, Known::IsolateFunc | Known::IsolateProc);
        // `TIsolateProc<T>` and `TIsolateFunc<T, R>` take each item (17.1)
        let items = k == Known::IsolateProc || inst.args.len() == 2;
        let failed = inst.args.iter().find_map(|a| {
            if frozen && let Some(c) = contained_class(p.types, *a) {
                return Some((*a, c, true));
            }
            cached(p.types, cache, *a).err().map(|e| (*a, e, false))
        });
        let Some((arg, e, class)) = failed else {
            continue;
        };
        // Without a place in the user's code, the outermost place in a definition, else the
        // declaration of the generic type
        let (origin, mut inner) = p.type_site(inst.id);
        let origin = match origin {
            Some(o) => o,
            None if !inner.is_empty() => inner.remove(0),
            None => {
                let d = p.types.get(inst.def);
                let unit = match &d.kind {
                    TypeKind::Record { unit, .. } | TypeKind::Class { unit, .. } => *unit,
                    _ => None,
                };
                let Some(&file) = unit.and_then(|u| p.unit_files.get(u as usize)) else {
                    continue;
                };
                Span::new(file, d.span)
            }
        };
        let arg_name = p.types.name(arg);
        let mut d = if class {
            Diagnostic::error(
                Code::E(795),
                format!("type argument `{arg_name}` of `{def}` cannot contain a class"),
                Stage::Sema,
            )
        } else {
            Diagnostic::error(
                Code::E(794),
                format!("type argument `{arg_name}` of `{def}` cannot be passed between isolates"),
                Stage::Sema,
            )
        };
        d = d.with_primary(origin, "");
        for s in inner {
            d = d.with_secondary(s, PASSED_HERE);
        }
        if class {
            if !e.path.is_empty() {
                d = d.with_note(format!(
                    "`{arg_name}` contains the class `{}` at `{}`",
                    p.types.name(e.ty),
                    e.path
                ));
            }
            d = d.with_note(
                "a frozen value is copied once and never changed; use a record, or `TFrozenDictionary<K, V>` for a dictionary",
            );
        } else {
            if let Some(n) = path_note(p.types, arg, &e) {
                d = d.with_note(n);
            }
            d = d.with_note(if frozen {
                "the value is copied when it is made and read from every isolate"
            } else if items {
                "each item is copied to the isolate that handles it, and the result is copied back"
            } else {
                "the result is copied to the isolate that waits for it"
            });
        }
        diags.push(d);
    }
}

/// W0028 (4.2): an exception class declaring a field whose type cannot be passed (a field of a
/// type parameter is decided by instantiation, without a warning).
fn check_exceptions(p: &Program<'_>, cache: &mut Cache, diags: &mut Vec<Diagnostic>) {
    for (i, def) in p.types.defs.iter().enumerate() {
        let id = TypeId(i as u32);
        let TypeKind::Class {
            fields,
            unit: Some(unit),
            ..
        } = &def.kind
        else {
            continue;
        };
        if p.types.instance_of(id).is_some() || !p.types.is_exception_class(id) {
            continue;
        }
        let Some(&file) = p.unit_files.get(*unit as usize) else {
            continue;
        };
        let found = fields.iter().find_map(|f| {
            if p.types.has_param(f.ty) {
                return None;
            }
            cached(p.types, cache, f.ty).err().map(|e| (f, e))
        });
        let Some((f, e)) = found else { continue };
        let name = def.name.clone().unwrap_or_default();
        let mut d = Diagnostic::warning(
            Code::W(28),
            format!("exception class `{name}` cannot be passed between isolates"),
            Stage::Sema,
        )
        .with_primary(Span::new(file, def.span), "")
        .with_secondary(Span::new(file, f.span), "declared here")
        .with_note(format!(
            "field `{}` has type `{}`, which cannot be passed between isolates",
            f.name,
            p.types.name(f.ty)
        ));
        if let Some(n) = path_note(p.types, f.ty, &e) {
            d = d.with_note(n);
        }
        diags.push(d.with_note(
            "in another isolate it is raised as `EIsolateError`, with the class name, the message and the stack trace",
        ));
    }
}

impl Sema<'_, '_> {
    /// Whether the variable `id` is captured by an anonymous method passed to another isolate
    /// between where it is declared and where it is used (2.4).
    fn isolate_captured(&self, id: VarId) -> bool {
        let (up, _) = self.var_origin(id);
        (0..up).any(|k| self.ctx_at(k).isolate)
    }

    /// E0791 (2.4) when the variable `id` written at `at` is captured by an anonymous method
    /// passed to another isolate. A loop variable of the routine declaring it stays E0707.
    pub(super) fn isolate_write(&mut self, id: VarId, at: TextRange) -> bool {
        if !self.isolate_captured(id) {
            return false;
        }
        let (up, var) = self.var_origin(id);
        if self.ctx_at(up).loop_vars.contains(&var) {
            return false;
        }
        let v = self.var(id).clone();
        let d = Diagnostic::error(
            Code::E(791),
            format!(
                "captured variable `{}` cannot be modified in an anonymous method that runs in another isolate",
                v.name
            ),
            Stage::Sema,
        )
        .with_primary(self.span(at), "a captured variable")
        .with_secondary(self.span(v.span), "declared here")
        .with_note("the anonymous method gets a copy of the variable when the isolate starts, so the change would not be seen outside")
        .with_note("copy it to a local variable and modify that");
        self.push(d);
        true
    }

    /// Whether a record method called on the variable `id` gets a copy (2.4): it is captured by
    /// an anonymous method passed to another isolate.
    pub(super) fn isolate_read_only(&self, id: VarId) -> bool {
        self.isolate_captured(id)
    }

    /// After the body of an anonymous method converted to `TIsolateProc` / `TIsolateFunc<T>`
    /// (`func`): E0792 where it first used `Self` (2.5), and what [`check_program`] checks of the
    /// variables it captured (`captures`: its own variable and where it was first used).
    pub(super) fn end_isolate_anon(
        &mut self,
        func: RoutineId,
        self_at: Option<TextRange>,
        captures: Vec<(VarId, TextRange)>,
    ) {
        if let Some(at) = self_at {
            let d = Diagnostic::error(
                Code::E(792),
                "an anonymous method that runs in another isolate cannot use `Self`",
                Stage::Sema,
            )
            .with_primary(self.span(at), "")
            .with_note("copy the fields it needs to local variables before the anonymous method, and use those");
            self.push(d);
        }
        // `Self` is E0792
        let hir = self.routines[func.0 as usize].hir.as_ref();
        let captures = captures
            .into_iter()
            .filter(|(v, _)| {
                hir.and_then(|h| h.vars.get(v.0 as usize))
                    .is_some_and(|x| !x.name.eq_ignore_ascii_case("self"))
            })
            .collect();
        self.instances.isolate.anons.insert(func, captures);
    }

    /// E0793 (2.2) for a value converted to `TIsolateProc` / `TIsolateFunc<T>` that is not an
    /// anonymous method written there, a global routine or a class method named by its type
    /// (`e` is the expression written, `x` its value of the expected type).
    pub(super) fn check_isolate_value(&mut self, x: Expr, expected: Ty, e: &ast::Expr) -> Expr {
        if !is_isolate_proc(&self.types, expected) || x.ty.is_error() {
            return x;
        }
        let ok = match &x.kind {
            ExprKind::Anon { .. } => true,
            ExprKind::RoutineRef(r) => self.named_by_type(*r, e),
            ExprKind::ToClosure(inner) => match &inner.kind {
                ExprKind::RoutineRef(r) => self.named_by_type(*r, e),
                _ => false,
            },
            ExprKind::MethodRef { base, .. } => {
                matches!(base.kind, ExprKind::ClassRefValue(_)) && self.base_is_type(e)
            }
            _ => x.ty == expected && !matches!(x.kind, ExprKind::NestedRef { .. }),
        };
        if ok {
            return x;
        }
        self.isolate_conversion_error(expected, x.span, false);
        err_expr(x.span)
    }

    /// E0793 (2.2) for a value of another procedural type converted to `TIsolateProc` /
    /// `TIsolateFunc<T>`: whether it was reported.
    pub(super) fn isolate_value_conversion(&mut self, e: &Expr, target: Ty) -> bool {
        if !is_isolate_proc(&self.types, target) || e.ty == target {
            return false;
        }
        self.isolate_conversion_error(target, e.span, true);
        true
    }

    fn isolate_conversion_error(&mut self, target: Ty, at: TextRange, value: bool) {
        let mut d = Diagnostic::error(
            Code::E(793),
            format!(
                "only an anonymous method, a global routine or a class method named by its type can be converted to `{}`",
                self.tn(target)
            ),
            Stage::Sema,
        )
        .with_primary(self.span(at), "");
        if value {
            d = d.with_note(
                "a value of another procedural type may share variables with the code that made it",
            );
        }
        d = d.with_note("write the anonymous method here, as in `procedure begin … end`");
        self.push(d);
    }

    /// Whether a routine value is a global routine, or a static method not reached through a
    /// value (`O.M` of an instance or a class reference variable).
    fn named_by_type(&mut self, r: RoutineId, e: &ast::Expr) -> bool {
        let info = &self.routines[r.0 as usize];
        if info.parent.is_some() {
            return false;
        }
        info.method_of.is_none() || !matches!(e, ast::Expr::Field(_)) || self.base_is_type(e)
    }

    /// Whether the methods named `name` of `class` called without `Self.` need no `Self`
    /// (2.5): they are all static, or, in an anonymous method passed to another isolate in a
    /// class method, class methods that are not virtual (called as through the class's name).
    pub(super) fn method_without_self(&mut self, class: TypeId, name: &str) -> bool {
        let set = self.method_set(class, name);
        // Only in a class method, whose `Self` is a class: in an instance method it is the
        // instance's class, which the class named here may not be
        let isolate = self.cur.iter().chain(self.outer.iter()).any(|c| c.isolate)
            && self.method_self_kind() == Some(super::types::SelfKind::Class);
        !set.is_empty()
            && set.iter().all(|r| {
                self.method_of_routine(*r).is_some_and(|(_, m)| {
                    m.self_kind == super::types::SelfKind::Static
                        || (isolate
                            && m.self_kind == super::types::SelfKind::Class
                            && m.vmt.is_none())
                })
            })
    }

    /// Whether `e` is `X.M` with `X` naming a type.
    fn base_is_type(&mut self, e: &ast::Expr) -> bool {
        let base = match e {
            ast::Expr::Field(f) => f.base(),
            ast::Expr::Paren(p) => return p.inner().is_some_and(|i| self.base_is_type(&i)),
            _ => None,
        };
        let Some(base) = base else { return false };
        matches!(
            self.dry_run(|s| s.resolve_name_expr(&base)),
            Some((Resolved::Type(_), ..))
        )
    }
}
