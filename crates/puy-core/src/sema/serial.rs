//! The typed conversion the analysis generates (`docs/spec/stdlib/Puy.Serialization/README.md`
//! 7, 8): the bodies of the instantiations of `SerialWrite<T>` / `SerialRead<T>` of
//! `Puy.Serialization`, made by the work list in place of the generic body (which is empty), and
//! the checks of their calls (E0713, E0796, E0797, E0798).
//!
//! A body writes or reads the value of `T` by the rules of chapters 4 and 8: a scalar with the
//! writer's or reader's methods (through `TSerialGen` where a check or a message is needed), a
//! record, a class, an array or a container member by member or element by element, a nested
//! value of such a type by calling the instantiation of its type (so each type's body is made
//! once, by the work list, without recursion).

use std::collections::{HashMap, HashSet};

use super::hir::*;
use super::hirwalk::{HirVisit, walk_routine};
use super::instances::Inst;
use super::keys::Gen;
use super::types::{Accessor, ClassProperty, Const, SelfKind, TOBJECT, Ty, TypeId, TypeKind};
use crate::diagnostics::{Code, Diagnostic, Stage};
use crate::source::{FileId, Span, TextRange};

/// The declarations of `Puy.Serialization` the generated bodies use, found once every unit is
/// analyzed (`None` when the program does not use the unit).
#[derive(Debug, Clone, Copy)]
pub(super) struct SerialNames {
    pub write: RoutineId,
    pub read: RoutineId,
    pub writer: TypeId,
    pub reader: TypeId,
    pub helpers: TypeId,
    /// `Puy.Json.TJsonDom` and `System.JSON.TJSONValue`, when the program has them: a member of
    /// the type `TJSONValue` is written and read by `TJsonDom` (`docs/spec/stdlib/Puy.Json/
    /// README.md` 3).
    pub dom: Option<(TypeId, TypeId)>,
}

/// `SerialRttiUseJson<T>`, `SerialRttiReadJson<T>`, `SerialLogUseJson<T>` and what their
/// instantiations' bodies call. Found apart from [`SerialNames`]: the routines are in a group of
/// their own (`TSerialHooks`), which a program reads without the conversions (`Puy.Logging`).
#[derive(Clone, Copy)]
pub(super) struct SerialHooks {
    /// `SerialRttiUseJson<T>`: its instantiation's body calls `TJsonDom.UseInRtti`, which sets
    /// the function `TSerialRtti` writes a `TJSONValue` with and `SerialJsonText`, when the
    /// program has `Puy.Json` (`docs/spec/stdlib/Puy.Serialization/README.md` 9).
    pub routine: RoutineId,
    /// `SerialRttiReadJson<T>`: the same for the function it reads one with
    /// (`TJsonDom.ReadInRtti`), apart so that a program that only writes has no reading.
    pub read_routine: RoutineId,
    /// `SerialLogUseJson<T>`: the same for `Puy.Logging`, whose call the module keeps only when a
    /// value a log writes as JSON can be made ([`Program::log_json`]).
    pub log_routine: RoutineId,
    /// `Puy.Json.TJsonDom`, when the program has it.
    pub dom: Option<TypeId>,
}

/// An argument of an attribute written on a declaration.
#[derive(Debug, Clone)]
pub(super) enum AttrArg {
    Const(Const),
    Class(TypeId),
}

/// The attributes of `Puy.Serialization` written on the declarations, by (unit, the name of the
/// declaration): the attribute class's name without `Attribute`, in lowercase, and the
/// arguments.
pub(super) type SerialAttrs = HashMap<(u32, TextRange), Vec<(String, Vec<AttrArg>)>>;

/// The attributes of the conversion (`docs/spec/stdlib/Puy.Serialization/README.md` 4.1).
const ATTRIBUTES: [&str; 16] = [
    "serialname",
    "jsonname",
    "tomlname",
    "csvname",
    "envname",
    "xmlname",
    "yamlname",
    "serialignore",
    "required",
    "serialomitdefault",
    "serialnaming",
    "denyunknownkeys",
    "serialsubtypes",
    "serialtypekey",
    "serialtypename",
    "serialasordinal",
];

/// The attributes that name a member in one format, with the ordinal of the format in
/// `TSerialFormat`.
const FORMAT_NAMES: [(&str, i128); 6] = [
    ("jsonname", 0),
    ("tomlname", 1),
    ("csvname", 2),
    ("envname", 3),
    ("xmlname", 4),
    ("yamlname", 8),
];

/// The attributes of `Puy.Serialization` among the attribute classes written on declarations.
pub(super) fn serial_attrs(attrs: &[AttrUse]) -> SerialAttrs {
    let mut out: SerialAttrs = HashMap::new();
    for a in attrs {
        let Some(short) = a.class.strip_prefix("Puy.Serialization.") else {
            continue;
        };
        let lower = short.to_ascii_lowercase();
        let Some(name) = lower.strip_suffix("attribute") else {
            continue;
        };
        if !ATTRIBUTES.contains(&name) {
            continue;
        }
        let args = a
            .args
            .iter()
            .filter_map(|e| match (&e.kind, &e.value) {
                (ExprKind::ClassRefValue(c), _) => Some(AttrArg::Class(*c)),
                (_, Some(c)) => Some(AttrArg::Const(c.clone())),
                _ => None,
            })
            .collect();
        out.entry((a.unit, a.decl))
            .or_default()
            .push((name.to_string(), args));
    }
    out
}

/// The naming rules of `TSerialNaming` (`docs/spec/stdlib/Puy.Serialization/README.md` 4.2): the
/// spellings of `snAsDeclared`, `snCamelCase`, `snSnakeCase`, `snKebabCase`, `snUpperSnakeCase`.
pub(super) fn naming_variants(name: &str) -> [String; 5] {
    let words = split_words(name);
    let lower: Vec<String> = words.iter().map(|w| w.to_ascii_lowercase()).collect();
    let mut camel = String::new();
    for (i, w) in lower.iter().enumerate() {
        if i == 0 {
            camel.push_str(w);
        } else {
            let mut cs = w.chars();
            if let Some(c) = cs.next() {
                camel.push(c.to_ascii_uppercase());
                camel.extend(cs);
            }
        }
    }
    [
        name.to_string(),
        camel,
        lower.join("_"),
        lower.join("-"),
        lower
            .iter()
            .map(|w| w.to_ascii_uppercase())
            .collect::<Vec<_>>()
            .join("_"),
    ]
}

/// The words of a name (4.2 step 2).
fn split_words(name: &str) -> Vec<String> {
    #[derive(PartialEq, Clone, Copy)]
    enum C {
        Upper,
        Lower,
        Digit,
    }
    let class = |c: char| {
        if c.is_ascii_uppercase() {
            C::Upper
        } else if c.is_ascii_digit() {
            C::Digit
        } else {
            C::Lower
        }
    };
    let mut words = Vec::new();
    for part in name.split('_').filter(|p| !p.is_empty()) {
        let cs: Vec<char> = part.chars().collect();
        let mut start = 0;
        for i in 1..cs.len() {
            let (prev, cur) = (class(cs[i - 1]), class(cs[i]));
            let split = match (prev, cur) {
                // Before an uppercase letter after a lowercase letter or a digit
                (C::Lower | C::Digit, C::Upper) => true,
                // Before the last uppercase letter of a run followed by a lowercase letter, unless
                // that is a lone `s` ending the word (`IDs`)
                (C::Upper, C::Lower) if i >= 2 && class(cs[i - 2]) == C::Upper => {
                    let lone_s =
                        cs[i] == 's' && cs.get(i + 1).is_none_or(|n| class(*n) != C::Lower);
                    if lone_s {
                        false
                    } else if i - 1 > start {
                        words.push(cs[start..i - 1].iter().collect());
                        start = i - 1;
                        false
                    } else {
                        false
                    }
                }
                _ => false,
            };
            if split {
                words.push(cs[start..i].iter().collect());
                start = i;
            }
        }
        words.push(cs[start..].iter().collect());
    }
    words
}

/// What a type is to the conversion (`docs/spec/stdlib/Puy.Serialization/README.md` 8.1).
#[derive(Debug, Clone)]
enum Kind {
    /// An integer type (with a subrange's bounds), written with `WriteInt64`.
    Int {
        lo: i128,
        hi: i128,
    },
    UInt64,
    Bool,
    Single,
    Double,
    Currency,
    Char,
    Str,
    Utf8,
    DateTime,
    Instant,
    TimeSpan,
    Guid,
    Bytes,
    /// An enumeration (or a subrange of one): the type whose values are named.
    Enum {
        names: Ty,
        lo: i128,
        hi: i128,
    },
    /// A set of the base `elem`.
    Set {
        elem: Ty,
        lo: i128,
        hi: i128,
    },
    /// `Nullable<T>`: the type argument.
    Nullable(Ty),
    Record,
    Class(TypeId),
    StaticArray,
    DynArray(Ty),
    /// `TList<T>` / `TObjectList<T>` (`owns`) / `THashSet<T>` (`set`).
    List {
        elem: Ty,
        owns: bool,
        set: bool,
    },
    /// `TDictionary<K, V>` / `TObjectDictionary<K, V>` (`owns`).
    Dict {
        key: Ty,
        value: Ty,
        owns: bool,
    },
    /// `TJSONValue` and its descendants (M5-180).
    JsonValue,
    /// A type that cannot be written (7.2).
    Bad,
}

impl Kind {
    /// Whether the body of the type's instantiation is written member by member or element by
    /// element (a value of the other types is written in place).
    fn compound(&self) -> bool {
        matches!(
            self,
            Kind::Record
                | Kind::Class(_)
                | Kind::StaticArray
                | Kind::DynArray(_)
                | Kind::List { .. }
                | Kind::Dict { .. }
        )
    }
}

/// A member written and read (4.3).
#[derive(Debug, Clone)]
struct Member {
    /// The declared name, without `&`.
    name: String,
    ty: Ty,
    access: Access,
    /// The name's position (the attributes, the secondary span of the diagnostics).
    span: TextRange,
    /// The unit declaring it (its attributes).
    unit: u32,
    /// The key's spellings: (format ordinal, name) of the format attributes, then the name of
    /// `[SerialName]` or the naming of the type, or the five spellings chosen at run time.
    formats: Vec<(i128, String)>,
    key: Key,
    required: bool,
    omit: bool,
    as_ordinal: bool,
    /// A property without `write` (read and skipped), and one without `read` (not written).
    read_only: bool,
    write_only: bool,
}

#[derive(Debug, Clone)]
enum Key {
    Fixed(String),
    Choose([String; 5]),
}

#[derive(Debug, Clone)]
enum Access {
    /// A field of a record (its index) or of a class (its slot).
    Field(u32),
    /// A property read and written through these (a field's slot or index, or a method).
    Prop {
        read: Option<Accessor>,
        write: Option<Accessor>,
    },
}

/// Where a generated body takes a value from and puts one: the parameter `V`, a member of it, an
/// element, a local.
#[derive(Debug, Clone)]
struct Slot {
    place: Place,
    ty: Ty,
}

/// The pieces of a body being built.
struct Body {
    g: Gen,
    vars: Vec<Var>,
}

impl Body {
    fn local(&mut self, name: &str, ty: Ty) -> u32 {
        let v = Var {
            written: true,
            ..self.g.decl(name, ty, VarKind::Local)
        };
        self.vars.push(v);
        (self.vars.len() - 1) as u32
    }

    fn var(&self, v: u32) -> Expr {
        self.g.var(v, self.vars[v as usize].ty)
    }

    fn place(&self, v: u32) -> Place {
        Place::Var(VarId(v), self.g.span)
    }

    fn str(&self, s: &str) -> Expr {
        self.g
            .constant(Const::Str(s.encode_utf16().collect()), Ty::String)
    }

    fn int(&self, n: i128) -> Expr {
        self.g.constant(Const::Int(n), Ty::Int64)
    }

    fn stmt(&self, kind: StmtKind) -> Stmt {
        Stmt {
            kind,
            span: self.g.span,
        }
    }

    fn expr_stmt(&self, e: Expr) -> Stmt {
        self.stmt(StmtKind::Expr(e))
    }

    fn assign(&self, target: Place, value: Expr) -> Stmt {
        self.stmt(StmtKind::Assign {
            target,
            value,
            check: Checks {
                overflow: false,
                range: false,
            },
            is_init: false,
        })
    }

    fn if_else(&self, branches: Vec<(Expr, Stmt)>, else_body: Option<Stmt>) -> Stmt {
        self.stmt(StmtKind::If {
            branches,
            else_body: else_body.map(Box::new),
        })
    }

    fn while_do(&self, cond: Expr, body: Stmt) -> Stmt {
        self.stmt(StmtKind::While {
            cond,
            body: Box::new(body),
        })
    }

    fn convert(&self, e: Expr, kind: Conversion, ty: Ty) -> Expr {
        self.g.expr(
            ExprKind::Convert {
                operand: Box::new(e),
                kind,
            },
            ty,
        )
    }

    /// `E = nil` of an instance.
    fn is_nil(&self, e: Expr) -> Expr {
        let nil = self.g.constant(Const::Nil, e.ty);
        self.g.binary(e, BinOp::Eq, nil, Calc::Ref, Ty::Boolean)
    }

    fn default(&self, ty: Ty) -> Expr {
        self.g.expr(
            ExprKind::Builtin {
                func: Builtin::Default,
                args: Vec::new(),
            },
            ty,
        )
    }

    fn class_type(&self, e: Expr) -> Expr {
        self.g.expr(
            ExprKind::ClassInfo {
                op: ClassInfoOp::ClassType,
                args: vec![e],
            },
            Ty::ClassRef(super::types::TCLASS),
        )
    }

    fn class_is(&self, e: Expr, class: TypeId) -> Expr {
        let r = self
            .g
            .expr(ExprKind::ClassRefValue(class), Ty::ClassRef(class));
        self.g
            .binary(self.class_type(e), BinOp::Eq, r, Calc::Ref, Ty::Boolean)
    }

    fn cast(&self, e: Expr, class: TypeId) -> Expr {
        if e.ty == Ty::Class(class) {
            return e;
        }
        self.g.expr(
            ExprKind::ClassCheck {
                operand: Box::new(e),
                class,
                op: ClassCheckOp::Cast,
            },
            Ty::Class(class),
        )
    }
}

/// A place read as an expression (`vars`: the body's variables, whose types the reads of a
/// variable have).
fn read_place_in(g: &Gen, vars: &[Var], p: &Place, ty: Ty) -> Expr {
    let read_place = |g: &Gen, p: &Place, ty: Ty| read_place_in(g, vars, p, ty);
    let place_ty = |p: &Place| place_ty_in(vars, p);
    match p {
        Place::Var(v, _) => g.var(v.0, vars.get(v.0 as usize).map_or(ty, |x| x.ty)),
        Place::Field {
            base,
            index,
            ty: fty,
            name,
        } => g.expr(
            ExprKind::Field {
                base: Box::new(read_place(g, base, place_ty(base))),
                index: *index,
                name: name.clone(),
            },
            *fty,
        ),
        Place::ObjField {
            base,
            slot,
            ty: fty,
            name,
        } => g.expr(
            ExprKind::ObjField {
                base: base.clone(),
                slot: *slot,
                name: name.clone(),
            },
            *fty,
        ),
        Place::Elem {
            base,
            index,
            ty: ety,
            ..
        } => g.expr(
            ExprKind::Elem {
                base: Box::new(read_place(g, base, place_ty(base))),
                index: index.clone(),
            },
            *ety,
        ),
        Place::Global(..) | Place::StrIndex { .. } => {
            unreachable!("a generated body has no global or string index place")
        }
    }
}

/// The type of a place a generated body builds.
fn place_ty_in(vars: &[Var], p: &Place) -> Ty {
    match p {
        Place::Field { ty, .. } | Place::ObjField { ty, .. } | Place::Elem { ty, .. } => *ty,
        Place::Var(v, _) => vars.get(v.0 as usize).map_or(Ty::Error, |x| x.ty),
        _ => Ty::Error,
    }
}

/// A full name without what is written between `<` and `>`.
fn without_type_params(name: &str) -> String {
    let mut depth = 0;
    name.chars()
        .filter(|c| {
            depth += i32::from(*c == '<');
            let kept = depth == 0;
            depth -= i32::from(*c == '>');
            kept
        })
        .collect()
}

impl Inst<'_> {
    /// The full name of a type's definition (an instantiation's generic definition), without the
    /// type parameters: `System.Generics.Collections.TDictionary`, and
    /// `….TDictionary.TKeyCollection` for a type nested in it.
    fn def_name(&self, id: TypeId) -> Option<String> {
        let def = self.types.generic_key(id).map_or(id, |(d, _)| d);
        self.types
            .get(def)
            .full_name
            .as_deref()
            .map(without_type_params)
    }

    /// Whether a distinct type is `TDateTime` or one of its distinct types (`TDate`, `TTime`).
    fn is_datetime(&self, ty: Ty) -> bool {
        let mut t = ty;
        while let Ty::Distinct(id) = t {
            if self.types.get(id).full_name.as_deref() == Some("System.TDateTime") {
                return true;
            }
            t = self.types.origin(t).unwrap_or(Ty::Error);
        }
        false
    }

    /// The class `TJSONValue` of `System.JSON`, when the program has it.
    fn is_json_value(&self, id: TypeId) -> bool {
        self.types
            .class_chain(id)
            .iter()
            .any(|c| self.types.get(*c).full_name.as_deref() == Some("System.JSON.TJSONValue"))
    }

    /// What a type is to the conversion (`docs/spec/stdlib/Puy.Serialization/README.md` 8.1,
    /// 8.2).
    fn serial_kind(&self, ty: Ty) -> Kind {
        if self.is_datetime(ty) {
            return Kind::DateTime;
        }
        let ty = self.types.root(ty);
        match ty {
            Ty::ShortInt
            | Ty::Byte
            | Ty::SmallInt
            | Ty::Word
            | Ty::Integer
            | Ty::Cardinal
            | Ty::Int64 => {
                let (lo, hi) = ty.range().unwrap_or((i64::MIN as i128, i64::MAX as i128));
                Kind::Int { lo, hi }
            }
            Ty::UInt64 => Kind::UInt64,
            Ty::Boolean => Kind::Bool,
            Ty::Single => Kind::Single,
            Ty::Double => Kind::Double,
            Ty::Currency => Kind::Currency,
            Ty::Char => Kind::Char,
            Ty::String => Kind::Str,
            Ty::Utf8String => Kind::Utf8,
            Ty::Enum(_) => {
                let (lo, hi) = self.types.ord_range(ty).unwrap_or((0, 0));
                Kind::Enum { names: ty, lo, hi }
            }
            Ty::Subrange(_) => {
                let base = self.types.root(self.types.base(ty));
                let (lo, hi) = self.types.ord_range(ty).unwrap_or((0, 0));
                match base {
                    Ty::Enum(_) => Kind::Enum {
                        names: base,
                        lo,
                        hi,
                    },
                    Ty::UInt64 => Kind::UInt64,
                    Ty::ShortInt
                    | Ty::Byte
                    | Ty::SmallInt
                    | Ty::Word
                    | Ty::Integer
                    | Ty::Cardinal
                    | Ty::Int64 => Kind::Int { lo, hi },
                    Ty::Char => Kind::Char,
                    Ty::Boolean => Kind::Bool,
                    _ => Kind::Bad,
                }
            }
            Ty::Set(_) | Ty::BigSet(_) => {
                let elem = self.types.set_base(ty).unwrap_or(Ty::Error);
                let (lo, hi) = self.types.set_range(ty).unwrap_or((0, 0));
                Kind::Set { elem, lo, hi }
            }
            Ty::Record(id) => match self.types.get(id).full_name.as_deref() {
                Some("System.TInstant") => Kind::Instant,
                Some("System.TTimeSpan") => Kind::TimeSpan,
                Some(super::types::TGUID_NAME) => Kind::Guid,
                Some("System.TValue") => Kind::Bad,
                _ => {
                    if self.def_name(id).as_deref() == Some("System.Nullable")
                        && let Some((_, args)) = self.types.generic_key(id)
                        && let Some(t) = args.first()
                    {
                        return Kind::Nullable(*t);
                    }
                    Kind::Record
                }
            },
            Ty::Array(_) => Kind::StaticArray,
            Ty::DynArray(_) | Ty::OpenArray(_) => {
                let elem = self.types.dyn_elem(ty).unwrap_or(Ty::Error);
                if self.types.root(elem) == Ty::Byte {
                    Kind::Bytes
                } else {
                    Kind::DynArray(elem)
                }
            }
            Ty::Class(id) | Ty::Weak(id) => {
                if id == TOBJECT {
                    return Kind::Bad;
                }
                if self.is_json_value(id) {
                    return Kind::JsonValue;
                }
                let args = self.types.generic_key(id).map(|(_, a)| a);
                match (self.def_name(id).as_deref(), args.as_deref()) {
                    (Some("System.Generics.Collections.TList"), Some([e])) => Kind::List {
                        elem: *e,
                        owns: false,
                        set: false,
                    },
                    (Some("System.Generics.Collections.TObjectList"), Some([e])) => Kind::List {
                        elem: *e,
                        owns: true,
                        set: false,
                    },
                    (Some("System.Generics.Collections.THashSet"), Some([e])) => Kind::List {
                        elem: *e,
                        owns: false,
                        set: true,
                    },
                    (Some("System.Generics.Collections.TDictionary"), Some([k, v])) => Kind::Dict {
                        key: *k,
                        value: *v,
                        owns: false,
                    },
                    (Some("System.Generics.Collections.TObjectDictionary"), Some([k, v])) => {
                        Kind::Dict {
                            key: *k,
                            value: *v,
                            owns: true,
                        }
                    }
                    (Some(n), Some(_))
                        if n.starts_with("System.Generics.Collections.")
                            || n.starts_with("Puy.Collections.") =>
                    {
                        Kind::Bad
                    }
                    _ => Kind::Class(id),
                }
            }
            _ => Kind::Bad,
        }
    }

    /// Whether the conversion writes the class `ty` as the array or object of its elements
    /// (`docs/spec/stdlib/Puy.Serialization/README.md` 8.1).
    pub(super) fn is_container(&self, ty: Ty) -> bool {
        matches!(self.serial_kind(ty), Kind::List { .. } | Kind::Dict { .. })
    }

    /// The attributes of `Puy.Serialization` written on a declaration.
    fn attrs_of(&self, unit: u32, span: TextRange) -> &[(String, Vec<AttrArg>)] {
        self.inst
            .serial_attrs
            .get(&(unit, span))
            .map_or(&[], |v| v.as_slice())
    }

    fn has_attr(&self, unit: u32, span: TextRange, name: &str) -> bool {
        self.attrs_of(unit, span).iter().any(|(n, _)| n == name)
    }

    fn attr_str(&self, unit: u32, span: TextRange, name: &str) -> Option<String> {
        self.attrs_of(unit, span).iter().find_map(|(n, args)| {
            (n == name)
                .then(|| match args.first() {
                    Some(AttrArg::Const(Const::Str(s))) => Some(String::from_utf16_lossy(s)),
                    _ => None,
                })
                .flatten()
        })
    }

    fn attr_int(&self, unit: u32, span: TextRange, name: &str) -> Option<i128> {
        self.attrs_of(unit, span).iter().find_map(|(n, args)| {
            (n == name)
                .then(|| match args.first() {
                    Some(AttrArg::Const(Const::Int(i))) => Some(*i),
                    _ => None,
                })
                .flatten()
        })
    }

    /// The unit declaring a type (its attributes), the definition's for an instantiation.
    fn type_unit(&self, id: TypeId) -> Option<u32> {
        let def = self.types.generic_key(id).map_or(id, |(d, _)| d);
        match &self.types.get(def).kind {
            TypeKind::Record { unit, .. }
            | TypeKind::Class { unit, .. }
            | TypeKind::Interface { unit, .. }
            | TypeKind::Enum { unit, .. } => *unit,
            _ => None,
        }
        .or_else(|| self.types.instance_of(id).map(|i| i.unit))
    }

    /// The attribute `name` written on the type `id` (an enumeration's too).
    fn type_attr(&self, id: TypeId, name: &str) -> bool {
        let span = self.types.get(id).span;
        self.type_unit(id)
            .is_some_and(|u| self.has_attr(u, span, name))
    }

    fn type_naming(&self, id: TypeId) -> Option<i128> {
        let span = self.types.get(id).span;
        self.type_unit(id)
            .and_then(|u| self.attr_int(u, span, "serialnaming"))
    }

    /// The names of an enumeration's ordinals `lo..=hi`, as `TSerialGen` takes them (an
    /// ordinal without a value has an empty name): the declared names in the naming of the
    /// type's `[SerialNaming]`.
    fn enum_names(&self, names: Ty, lo: i128, hi: i128) -> String {
        let naming = match names {
            Ty::Enum(id) => self.type_naming(id).unwrap_or(0),
            _ => 0,
        };
        let values = self.types.enum_values(names);
        let mut out = Vec::new();
        let mut o = lo;
        while o <= hi {
            let name = values
                .iter()
                .find(|v| v.ord == o)
                .map(|v| naming_variants(v.name.trim_start_matches('&'))[naming as usize].clone())
                .unwrap_or_default();
            out.push(name);
            o += 1;
        }
        out.join(",")
    }

    /// The members of a record or a class written and read, in order (4.3), with their keys
    /// (4.2).
    fn serial_members(&self, ty: Ty) -> Vec<Member> {
        let mut out = Vec::new();
        let chain: Vec<TypeId> = match ty {
            Ty::Record(id) => vec![id],
            Ty::Class(id) => {
                let mut c = self.types.class_chain(id);
                c.reverse();
                c
            }
            _ => return out,
        };
        for owner in chain {
            if owner == TOBJECT {
                continue;
            }
            let unit = self.type_unit(owner).unwrap_or(u32::MAX);
            let naming = self.type_naming(owner);
            let mut push = |s: &Self,
                            name: &str,
                            mty: Ty,
                            access: Access,
                            span: TextRange,
                            ro: bool,
                            wo: bool| {
                if s.has_attr(unit, span, "serialignore") {
                    return;
                }
                let bare = name.trim_start_matches('&').to_string();
                let formats: Vec<(i128, String)> = FORMAT_NAMES
                    .iter()
                    .filter_map(|(a, f)| s.attr_str(unit, span, a).map(|n| (*f, n)))
                    .collect();
                let key = match (s.attr_str(unit, span, "serialname"), naming) {
                    (Some(n), _) => Key::Fixed(n),
                    (None, Some(k)) => Key::Fixed(naming_variants(&bare)[k as usize].clone()),
                    (None, None) => Key::Choose(naming_variants(&bare)),
                };
                out.push(Member {
                    name: bare,
                    ty: mty,
                    access,
                    span,
                    unit,
                    formats,
                    key,
                    required: s.has_attr(unit, span, "required"),
                    omit: s.has_attr(unit, span, "serialomitdefault")
                        || s.type_attr(owner, "serialomitdefault"),
                    as_ordinal: s.has_attr(unit, span, "serialasordinal"),
                    read_only: ro,
                    write_only: wo,
                });
            };
            match &self.types.get(owner).kind {
                TypeKind::Record { fields, .. } => {
                    for (i, f) in fields.iter().enumerate() {
                        if f.vis.is_public() && !matches!(f.ty, Ty::Weak(_)) {
                            push(
                                self,
                                &f.name,
                                f.ty,
                                Access::Field(i as u32),
                                f.span,
                                false,
                                false,
                            );
                        }
                    }
                }
                TypeKind::Class { fields, .. } => {
                    for f in fields {
                        if f.vis.is_public() && !matches!(f.ty, Ty::Weak(_)) {
                            push(
                                self,
                                &f.name,
                                f.ty,
                                Access::Field(f.slot),
                                f.span,
                                false,
                                false,
                            );
                        }
                    }
                }
                _ => {}
            }
            let props: Vec<ClassProperty> = self.types.class_properties(owner).to_vec();
            for p in props {
                if !p.vis.is_public() || p.is_class || !p.params.is_empty() || p.index.is_some() {
                    continue;
                }
                if matches!(p.ty, Ty::Weak(_)) {
                    continue;
                }
                let ro = p.write.is_none();
                let wo = p.read.is_none();
                push(
                    self,
                    &p.name,
                    p.ty,
                    Access::Prop {
                        read: p.read.clone(),
                        write: p.write.clone(),
                    },
                    p.span,
                    ro,
                    wo,
                );
            }
        }
        out
    }

    /// The constructor without arguments a class is created with when read (8.4): `Ok(None)`
    /// for the built-in `TObject.Create`, `Err` when the class has none it can call.
    fn plain_ctor(&self, class: TypeId) -> Result<Option<(RoutineId, Dispatch)>, ()> {
        let Some(m) = self.types.plain_ctor(class).map_err(|_| ())? else {
            return Ok(None);
        };
        let r = m
            .routine
            .expect("`TypeTable::plain_ctor` gives a constructor with a routine");
        let sealed = matches!(
            self.types.get(class).kind,
            TypeKind::Class { sealed: true, .. }
        );
        let dispatch = match m.vmt {
            Some(k) if !sealed && !m.is_final => Dispatch::Virtual(k),
            _ => Dispatch::Method,
        };
        Ok(Some((r, dispatch)))
    }

    /// A method of a class of `Puy.Serialization` or of a container by name (and the number of
    /// its parameters): its routine and how it is called.
    pub(super) fn named_method(
        &self,
        class: TypeId,
        name: &str,
        params: usize,
    ) -> Option<(RoutineId, Dispatch, Option<Ty>)> {
        for c in self.types.class_chain(class) {
            for m in self.types.class_methods(c) {
                if !m.name.eq_ignore_ascii_case(name) || m.params.len() != params {
                    continue;
                }
                let r = m.routine?;
                let sealed = matches!(
                    self.types.get(class).kind,
                    TypeKind::Class { sealed: true, .. }
                );
                let dispatch = match (m.self_kind, m.vmt) {
                    (SelfKind::Static, _) => Dispatch::Routine,
                    (SelfKind::Instance, Some(k)) if !(sealed || m.is_final) || m.is_abstract => {
                        Dispatch::Virtual(k)
                    }
                    (SelfKind::Instance, _) => Dispatch::Method,
                    (SelfKind::Class, _) => Dispatch::Routine,
                };
                return Some((r, dispatch, m.ret));
            }
        }
        None
    }

    /// The dispatch of a property's accessor method of a class.
    fn accessor_dispatch(&self, class: TypeId, r: RoutineId) -> Dispatch {
        if self.types.is_record(class) {
            return Dispatch::Routine;
        }
        let sealed = matches!(
            self.types.get(class).kind,
            TypeKind::Class { sealed: true, .. }
        );
        for c in self.types.class_chain(class) {
            for m in self.types.class_methods(c) {
                if m.routine == Some(r) {
                    return match m.vmt {
                        Some(k) if !(sealed || m.is_final) || m.is_abstract => Dispatch::Virtual(k),
                        _ => Dispatch::Method,
                    };
                }
            }
        }
        Dispatch::Method
    }
}

/// The builder of the body of one instantiation.
struct Maker<'a, 'x> {
    inst: &'a mut Inst<'x>,
    names: SerialNames,
    b: Body,
    write: bool,
    /// Locals made once: the naming and the format read from the writer or reader.
    naming: Option<u32>,
    format: Option<u32>,
}

impl Maker<'_, '_> {
    /// A static method of `TSerialGen` called.
    fn gen_call(&mut self, name: &str, args: Vec<CallArg>) -> Expr {
        let (r, _, ret) = self
            .inst
            .named_method(self.names.helpers, name, args.len())
            .unwrap_or_else(|| panic!("`TSerialGen.{name}` is declared in Puy.Serialization"));
        self.b.g.expr(
            ExprKind::Call {
                routine: r,
                args,
                dispatch: Dispatch::Routine,
            },
            ret.unwrap_or(Ty::Error),
        )
    }

    /// A method of the writer or reader (`W` / `R`, the first parameter) called.
    fn io_call(&mut self, name: &str, mut args: Vec<CallArg>) -> Expr {
        let class = if self.write {
            self.names.writer
        } else {
            self.names.reader
        };
        let (r, dispatch, ret) = self
            .inst
            .named_method(class, name, args.len())
            .unwrap_or_else(|| panic!("`{name}` is a method of the writer or reader"));
        args.insert(0, CallArg::Value(self.b.var(0)));
        self.b.g.expr(
            ExprKind::Call {
                routine: r,
                args,
                dispatch,
            },
            ret.unwrap_or(Ty::Error),
        )
    }

    /// A property of the writer or reader read (`Path`, `ErrorCount`): through its field or its
    /// getter.
    fn io_prop(&mut self, name: &str) -> Expr {
        let class = if self.write {
            self.names.writer
        } else {
            self.names.reader
        };
        let p = self
            .inst
            .types
            .class_properties(class)
            .iter()
            .find(|p| p.name.eq_ignore_ascii_case(name))
            .cloned()
            .unwrap_or_else(|| panic!("`{name}` is a property of the writer or reader"));
        match p.read {
            Some(Accessor::Field { slot, name, ty }) => self.b.g.expr(
                ExprKind::ObjField {
                    base: Box::new(self.b.var(0)),
                    slot,
                    name,
                },
                ty,
            ),
            Some(Accessor::Method(r)) => self.b.g.expr(
                ExprKind::Call {
                    routine: r,
                    args: vec![CallArg::Value(self.b.var(0))],
                    dispatch: Dispatch::Method,
                },
                p.ty,
            ),
            _ => unreachable!("the properties read are not class vars"),
        }
    }

    fn io(&self) -> CallArg {
        CallArg::Value(self.b.var(0))
    }

    fn out(&self, v: u32) -> CallArg {
        CallArg::Ref {
            place: self.b.place(v),
            is_out: true,
        }
    }

    /// `SerialWrite<T>(W, V, Shapes)` / `SerialRead<T>(R, V, Shapes)` of a nested value.
    fn nested(&mut self, ty: Ty, slot: &Slot) -> Stmt {
        let base = if self.write {
            self.names.write
        } else {
            self.names.read
        };
        let r = self
            .inst
            .instantiate_routine(base, vec![ty], None)
            .expect("an instantiation of a type without type parameters");
        let v = if self.write {
            CallArg::Value(read_place_in(&self.b.g, &self.b.vars, &slot.place, slot.ty))
        } else {
            CallArg::Ref {
                place: slot.place.clone(),
                is_out: false,
            }
        };
        let call = self.b.g.expr(
            ExprKind::Call {
                routine: r,
                args: vec![self.io(), v, CallArg::Value(self.b.var(2))],
                dispatch: Dispatch::Routine,
            },
            Ty::Error,
        );
        self.b.expr_stmt(call)
    }

    /// The ordinal of an ordinal value as `Int64`.
    fn ordinal(&self, e: Expr) -> Expr {
        let root = self.inst.types.root(e.ty);
        let base = self.inst.types.root(self.inst.types.base(root));
        match base {
            Ty::Enum(_) | Ty::Char | Ty::Boolean => {
                self.b.convert(e, Conversion::OrdToInt, Ty::Int64)
            }
            Ty::Int64 => e,
            _ => self.b.convert(
                e,
                Conversion::Int {
                    to: Ty::Int64,
                    check: false,
                },
                Ty::Int64,
            ),
        }
    }

    /// An `Int64` ordinal as a value of the ordinal type `ty`.
    fn ordinal_value(&self, e: Expr, ty: Ty) -> Expr {
        let root = self.inst.types.root(ty);
        match root {
            Ty::Enum(_) | Ty::Subrange(_) => self.b.convert(
                e,
                Conversion::Range {
                    to: root,
                    check: false,
                },
                root,
            ),
            Ty::Char => self
                .b
                .convert(e, Conversion::IntToChar { check: false }, Ty::Char),
            Ty::Boolean => self.b.convert(e, Conversion::IntToBool, Ty::Boolean),
            Ty::Int64 => e,
            t => self.b.convert(
                e,
                Conversion::Int {
                    to: t,
                    check: false,
                },
                t,
            ),
        }
    }

    /// The statements writing the value in `slot` (8.1): in place for a scalar, by the
    /// instantiation of its type for the others. `as_ordinal`: the member's `[SerialAsOrdinal]`.
    fn write_value(&mut self, slot: &Slot, as_ordinal: bool) -> Vec<Stmt> {
        let kind = self.inst.serial_kind(slot.ty);
        let value = || read_place_in(&self.b.g, &self.b.vars, &slot.place, slot.ty);
        let call1 = |m: &mut Self, name: &str, e: Expr| {
            let c = m.io_call(name, vec![CallArg::Value(e)]);
            vec![m.b.expr_stmt(c)]
        };
        match kind {
            Kind::Int { .. } => {
                let e = self.ordinal(value());
                call1(self, "WriteInt64", e)
            }
            Kind::UInt64 => call1(self, "WriteUInt64", value()),
            Kind::Bool => call1(self, "WriteBoolean", value()),
            Kind::Single => call1(self, "WriteSingle", value()),
            Kind::Double => call1(self, "WriteDouble", value()),
            Kind::Currency => call1(self, "WriteCurrency", value()),
            Kind::Str => call1(self, "WriteString", value()),
            Kind::DateTime => call1(self, "WriteDateTime", value()),
            Kind::Instant => call1(self, "WriteInstant", value()),
            Kind::Bytes => call1(self, "WriteBytes", value()),
            Kind::Char | Kind::Utf8 | Kind::TimeSpan | Kind::Guid => {
                let name = match kind {
                    Kind::Char => "WriteChar",
                    Kind::Utf8 => "WriteUtf8",
                    Kind::Guid => "WriteGuid",
                    _ => "WriteTimeSpan",
                };
                let c = self.gen_call(name, vec![self.io(), CallArg::Value(value())]);
                vec![self.b.expr_stmt(c)]
            }
            Kind::Enum { names, lo, hi } => {
                let ord = self.ordinal(value());
                let s = self.write_enum(ord, names, lo, hi, as_ordinal);
                vec![s]
            }
            Kind::Set { elem, lo, hi } => self.write_set(slot, elem, lo, hi, as_ordinal),
            Kind::Nullable(_) => {
                let (has, val) = self.nullable_fields(slot);
                let inner = self.write_value(&val, as_ordinal);
                let null = self.io_call("WriteNull", vec![]);
                let then = self.b.g.block(inner);
                vec![self.b.if_else(
                    vec![(
                        read_place_in(&self.b.g, &self.b.vars, &has.place, Ty::Boolean),
                        then,
                    )],
                    Some(self.b.expr_stmt(null)),
                )]
            }
            Kind::JsonValue => {
                let Some((dom, json)) = self.names.dom else {
                    return Vec::new();
                };
                let v = self.b.cast(value(), json);
                let c = self.dom_call("WriteValue", dom, vec![self.io(), CallArg::Value(v)]);
                vec![self.b.expr_stmt(c)]
            }
            // Reported by the checks of the calls
            Kind::Bad => Vec::new(),
            _ => vec![self.nested(slot.ty, slot)],
        }
    }

    /// A static method of `Puy.Json.TJsonDom` called.
    fn dom_call(&mut self, name: &str, dom: TypeId, args: Vec<CallArg>) -> Expr {
        let (r, _, ret) = self
            .inst
            .named_method(dom, name, args.len())
            .unwrap_or_else(|| panic!("`TJsonDom.{name}` is declared in Puy.Json"));
        self.b.g.expr(
            ExprKind::Call {
                routine: r,
                args,
                dispatch: Dispatch::Routine,
            },
            ret.unwrap_or(Ty::Error),
        )
    }

    /// `TSerialGen.WriteEnum(W, Ord, Names, Low, AsOrdinal)`.
    fn write_enum(&mut self, ord: Expr, names: Ty, lo: i128, hi: i128, as_ordinal: bool) -> Stmt {
        let as_ordinal = as_ordinal || self.enum_as_ordinal(names);
        let names_text = self.inst.enum_names(names, lo, hi);
        let args = vec![
            self.io(),
            CallArg::Value(ord),
            CallArg::Value(self.b.str(&names_text)),
            CallArg::Value(self.b.int(lo)),
            CallArg::Value(self.b.g.boolean(as_ordinal)),
        ];
        let c = self.gen_call("WriteEnum", args);
        self.b.expr_stmt(c)
    }

    /// Whether the values of an enumeration type are written as ordinals (the type's
    /// `[SerialAsOrdinal]`), or are not names (a set of integers or characters).
    fn enum_as_ordinal(&self, names: Ty) -> bool {
        match names {
            Ty::Enum(id) => self.inst.type_attr(id, "serialasordinal"),
            _ => true,
        }
    }

    /// The fields `FHasValue` and `FValue` of a `Nullable<T>` in `slot`.
    fn nullable_fields(&self, slot: &Slot) -> (Slot, Slot) {
        let fields = self
            .inst
            .types
            .fields(self.inst.types.root(slot.ty))
            .to_vec();
        let field = |i: usize| Slot {
            place: Place::Field {
                base: Box::new(slot.place.clone()),
                index: i as u32,
                ty: fields[i].ty,
                name: fields[i].name.clone(),
            },
            ty: fields[i].ty,
        };
        (field(0), field(1))
    }

    /// The elements of a set in ordinal order (8.1).
    fn write_set(
        &mut self,
        slot: &Slot,
        elem: Ty,
        lo: i128,
        hi: i128,
        as_ordinal: bool,
    ) -> Vec<Stmt> {
        let n = self.b.local("N", Ty::Int64);
        let i = self.b.local("I", Ty::Int64);
        let in_set = |m: &Self| {
            let e = m.ordinal_value(m.b.var(i), elem);
            m.b.g.binary(
                e,
                BinOp::In,
                read_place_in(&m.b.g, &m.b.vars, &slot.place, slot.ty),
                Calc::SetIn,
                Ty::Boolean,
            )
        };
        let count = self.b.if_else(
            vec![(
                in_set(self),
                self.b.stmt(StmtKind::IncDec {
                    target: self.b.place(n),
                    target_ty: Ty::Int64,
                    delta: None,
                    negative: false,
                    calc: Ty::Int64,
                    checks: Checks {
                        overflow: false,
                        range: false,
                    },
                }),
            )],
            None,
        );
        let names = match self.inst.types.root(elem) {
            Ty::Enum(_) => self.inst.types.root(elem),
            t => match self.inst.types.root(self.inst.types.base(t)) {
                e @ Ty::Enum(_) => e,
                _ => Ty::Error,
            },
        };
        let begin = self.io_call("BeginArray", vec![CallArg::Value(self.b.var(n))]);
        let w = self.write_enum(
            self.b.var(i),
            names,
            lo,
            hi,
            as_ordinal || names == Ty::Error,
        );
        let write = self.b.if_else(vec![(in_set(self), w)], None);
        let end = self.io_call("EndArray", vec![]);
        vec![
            self.b.assign(self.b.place(n), self.b.int(0)),
            self.b.g.for_to(i, self.b.int(lo), self.b.int(hi), count),
            self.b.expr_stmt(begin),
            self.b.g.for_to(i, self.b.int(lo), self.b.int(hi), write),
            self.b.expr_stmt(end),
        ]
    }

    /// The statements reading the value into `slot` (8.1): in place for a scalar (the slot is
    /// written only when the value read fits), by the instantiation of its type for the others.
    fn read_value(&mut self, slot: &Slot, as_ordinal: bool) -> Vec<Stmt> {
        let kind = self.inst.serial_kind(slot.ty);
        let read_tmp = |m: &mut Self,
                        tmp_ty: Ty,
                        call: &dyn Fn(&mut Self, CallArg) -> Expr,
                        conv: &dyn Fn(&Self, Expr) -> Expr| {
            let t = m.b.local("T", tmp_ty);
            let c = call(m, m.out(t));
            let value = conv(m, m.b.var(t));
            vec![m.b.if_else(vec![(c, m.b.assign(slot.place.clone(), value))], None)]
        };
        let same = |_: &Self, e: Expr| e;
        match kind {
            Kind::Int { lo, hi } => {
                let name = self.inst.types.name(slot.ty);
                let ty = slot.ty;
                read_tmp(
                    self,
                    Ty::Int64,
                    &|m, out| {
                        let args = vec![
                            m.io(),
                            CallArg::Value(m.b.int(lo)),
                            CallArg::Value(m.b.int(hi)),
                            CallArg::Value(m.b.str(&name)),
                            out,
                        ];
                        m.gen_call("ReadInt", args)
                    },
                    &|m, e| m.ordinal_value(e, ty),
                )
            }
            Kind::UInt64
            | Kind::Bool
            | Kind::Single
            | Kind::Double
            | Kind::Currency
            | Kind::Str
            | Kind::DateTime
            | Kind::Instant
            | Kind::Bytes => {
                let name = match kind {
                    Kind::UInt64 => "ReadUInt64",
                    Kind::Bool => "ReadBoolean",
                    Kind::Single => "ReadSingle",
                    Kind::Double => "ReadDouble",
                    Kind::Currency => "ReadCurrency",
                    Kind::Str => "ReadString",
                    Kind::DateTime => "ReadDateTime",
                    Kind::Instant => "ReadInstant",
                    _ => "ReadBytes",
                };
                let tmp = self.inst.types.root(slot.ty);
                let tmp = if matches!(kind, Kind::DateTime) {
                    slot.ty
                } else {
                    tmp
                };
                read_tmp(self, tmp, &|m, out| m.io_call(name, vec![out]), &same)
            }
            Kind::Char | Kind::Utf8 | Kind::TimeSpan | Kind::Guid => {
                let (name, tmp) = match kind {
                    Kind::Char => ("ReadChar", Ty::Char),
                    Kind::Utf8 => ("ReadUtf8", Ty::Utf8String),
                    Kind::Guid => ("ReadGuid", slot.ty),
                    _ => ("ReadTimeSpan", self.inst.types.root(slot.ty)),
                };
                let ty = slot.ty;
                let conv = move |m: &Self, e: Expr| {
                    // A subrange of `Char` is written back as its type
                    if matches!(m.inst.serial_kind(ty), Kind::Char)
                        && m.inst.types.root(ty) != Ty::Char
                    {
                        m.ordinal_value(m.ordinal(e), ty)
                    } else {
                        e
                    }
                };
                read_tmp(
                    self,
                    tmp,
                    &|m, out| {
                        let io = m.io();
                        m.gen_call(name, vec![io, out])
                    },
                    &conv,
                )
            }
            Kind::Enum { names, lo, hi } => {
                let as_ordinal = as_ordinal || self.enum_as_ordinal(names);
                let ty = slot.ty;
                read_tmp(
                    self,
                    Ty::Int64,
                    &|m, out| m.read_enum_call(names, lo, hi, as_ordinal, out),
                    &|m, e| m.ordinal_value(e, ty),
                )
            }
            Kind::Set { elem, lo, hi } => self.read_set(slot, elem, lo, hi, as_ordinal),
            Kind::Nullable(t) => {
                let (has, val) = self.nullable_fields(slot);
                let tmp = self.b.local("T", t);
                let count = self.b.local("N", Ty::Integer);
                let tmp_slot = Slot {
                    place: self.b.place(tmp),
                    ty: t,
                };
                let mut stmts = vec![self.b.assign(
                    self.b.place(tmp),
                    read_place_in(&self.b.g, &self.b.vars, &val.place, t),
                )];
                let ec = self.io_prop("ErrorCount");
                stmts.push(self.b.assign(self.b.place(count), ec));
                stmts.extend(self.read_value(&tmp_slot, as_ordinal));
                let ec = self.io_prop("ErrorCount");
                let ok = self.b.g.binary(
                    ec,
                    BinOp::Eq,
                    self.b.var(count),
                    Calc::Int(Ty::Int64),
                    Ty::Boolean,
                );
                stmts.push(self.b.if_else(
                    vec![(
                        ok,
                        self.b.g.block(vec![
                            self.b.assign(val.place.clone(), self.b.var(tmp)),
                            self.b.assign(has.place.clone(), self.b.g.boolean(true)),
                        ]),
                    )],
                    None,
                ));
                let null = self.io_call("TryReadNull", vec![]);
                let clear = self.b.assign(slot.place.clone(), self.b.default(slot.ty));
                vec![
                    self.b
                        .if_else(vec![(null, clear)], Some(self.b.g.block(stmts))),
                ]
            }
            Kind::JsonValue if self.names.dom.is_some() => {
                let (dom, value) = self.names.dom.expect("tested");
                let static_class = match self.inst.types.root(slot.ty) {
                    Ty::Class(id) | Ty::Weak(id) => id,
                    _ => value,
                };
                let t = self.b.local("T", Ty::Class(value));
                let class = self.b.g.expr(
                    ExprKind::ClassRefValue(static_class),
                    Ty::ClassRef(super::types::TCLASS),
                );
                let args = vec![self.io(), CallArg::Value(class), self.out(t)];
                let read = self.dom_call("ReadValue", dom, args);
                let v = self.b.cast(self.b.var(t), static_class);
                vec![
                    self.b
                        .if_else(vec![(read, self.b.assign(slot.place.clone(), v))], None),
                ]
            }
            Kind::Bad | Kind::JsonValue => {
                let c = self.io_call("Skip", vec![]);
                vec![self.b.expr_stmt(c)]
            }
            _ => vec![self.nested(slot.ty, slot)],
        }
    }

    /// `TSerialGen.ReadEnum(R, Names, Low, High, TypeName, AsOrdinal, Out)`.
    fn read_enum_call(
        &mut self,
        names: Ty,
        lo: i128,
        hi: i128,
        as_ordinal: bool,
        out: CallArg,
    ) -> Expr {
        let shown = names;
        self.read_ordinal_call(names, shown, lo, hi, as_ordinal, out)
    }

    /// [`Maker::read_enum_call`] whose messages name the type `shown` (the element type of a set
    /// of integers or characters, whose values have no names).
    fn read_ordinal_call(
        &mut self,
        names: Ty,
        shown: Ty,
        lo: i128,
        hi: i128,
        as_ordinal: bool,
        out: CallArg,
    ) -> Expr {
        let text = self.inst.enum_names(names, lo, hi);
        let type_name = self.inst.types.name(shown);
        let args = vec![
            self.io(),
            CallArg::Value(self.b.str(&text)),
            CallArg::Value(self.b.int(lo)),
            CallArg::Value(self.b.int(hi)),
            CallArg::Value(self.b.str(&type_name)),
            CallArg::Value(self.b.g.boolean(as_ordinal)),
            out,
        ];
        self.gen_call("ReadEnum", args)
    }

    /// The elements of a set read (8.1): the set made again from the elements read.
    fn read_set(
        &mut self,
        slot: &Slot,
        elem: Ty,
        lo: i128,
        hi: i128,
        as_ordinal: bool,
    ) -> Vec<Stmt> {
        let set_ty = self.inst.types.root(slot.ty);
        let acc = self.b.local("S", set_ty);
        let e = self.b.local("E", Ty::Int64);
        let names = match self
            .inst
            .types
            .root(self.inst.types.base(self.inst.types.root(elem)))
        {
            t @ Ty::Enum(_) => t,
            _ => Ty::Error,
        };
        let as_ordinal = as_ordinal || self.enum_as_ordinal(names);
        let out = self.out(e);
        let shown = if names == Ty::Error { elem } else { names };
        let read = self.read_ordinal_call(names, shown, lo, hi, as_ordinal, out);
        let include = self.b.stmt(StmtKind::SetElem {
            target: self.b.place(acc),
            elem: self.ordinal_value(self.b.var(e), elem),
            exclude: false,
            check: false,
        });
        let next = self.io_call("NextElement", vec![]);
        let begin = self.io_call("BeginArray", vec![]);
        let body = vec![
            self.b.assign(
                self.b.place(acc),
                self.b.g.constant(Const::Set(Vec::new()), set_ty),
            ),
            self.b
                .while_do(next, self.b.if_else(vec![(read, include)], None)),
            self.b.assign(slot.place.clone(), self.b.var(acc)),
        ];
        vec![self.b.if_else(vec![(begin, self.b.g.block(body))], None)]
    }

    /// The local holding the key of a member, assigned once at the start of the body (4.2):
    /// the format's attribute, `[SerialName]` or the naming of the type, or the spelling of
    /// `Options.Naming`.
    fn key_local(&mut self, m: &Member, prologue: &mut Vec<Stmt>) -> u32 {
        let k = self.b.local("K", Ty::String);
        let base = match &m.key {
            Key::Fixed(s) => self.b.str(s),
            Key::Choose(v) => {
                let nm = self.naming_local(prologue);
                let mut args = vec![CallArg::Value(self.b.var(nm))];
                args.extend(v.iter().map(|s| CallArg::Value(self.b.str(s))));
                self.gen_call("Choose", args)
            }
        };
        if m.formats.is_empty() {
            prologue.push(self.b.assign(self.b.place(k), base));
            return k;
        }
        let fmt = self.format_local(prologue);
        let fmt_ty = self.b.vars[fmt as usize].ty;
        let branches = m
            .formats
            .iter()
            .map(|(f, n)| {
                let c = self.b.g.binary(
                    self.b.var(fmt),
                    BinOp::Eq,
                    self.b.g.constant(Const::Int(*f), fmt_ty),
                    Calc::Ord,
                    Ty::Boolean,
                );
                (c, self.b.assign(self.b.place(k), self.b.str(n)))
            })
            .collect();
        let other = self.b.assign(self.b.place(k), base);
        prologue.push(self.b.if_else(branches, Some(other)));
        k
    }

    fn naming_local(&mut self, prologue: &mut Vec<Stmt>) -> u32 {
        if let Some(v) = self.naming {
            return v;
        }
        let name = if self.write {
            "WriterNaming"
        } else {
            "ReaderNaming"
        };
        let c = self.gen_call(name, vec![self.io()]);
        let v = self.b.local("Naming", c.ty);
        prologue.push(self.b.assign(self.b.place(v), c));
        self.naming = Some(v);
        v
    }

    fn format_local(&mut self, prologue: &mut Vec<Stmt>) -> u32 {
        if let Some(v) = self.format {
            return v;
        }
        let name = if self.write {
            "WriterFormat"
        } else {
            "ReaderFormat"
        };
        let c = self.gen_call(name, vec![self.io()]);
        let v = self.b.local("Format", c.ty);
        prologue.push(self.b.assign(self.b.place(v), c));
        self.format = Some(v);
        v
    }

    /// The slot of a member of the value `obj` (a record place, or a class instance).
    fn member_slot(&self, owner: Ty, obj: &Slot, acc: &Accessor) -> Option<Slot> {
        match (acc, owner) {
            (Accessor::Field { slot, name, ty }, Ty::Record(_)) => Some(Slot {
                place: Place::Field {
                    base: Box::new(obj.place.clone()),
                    index: *slot,
                    ty: *ty,
                    name: name.clone(),
                },
                ty: *ty,
            }),
            (Accessor::Field { slot, name, ty }, _) => Some(Slot {
                place: Place::ObjField {
                    base: Box::new(read_place_in(&self.b.g, &self.b.vars, &obj.place, obj.ty)),
                    slot: *slot,
                    ty: *ty,
                    name: name.clone(),
                },
                ty: *ty,
            }),
            _ => None,
        }
    }

    /// The accessor of a field member.
    fn field_accessor(m: &Member) -> Option<Accessor> {
        let Access::Field(i) = m.access else {
            return None;
        };
        Some(Accessor::Field {
            slot: i,
            name: m.name.clone(),
            ty: m.ty,
        })
    }

    /// The statements writing the members of `obj` (whose type is `owner`), after `BeginObject`.
    fn write_members(&mut self, owner: Ty, obj: &Slot, prologue: &mut Vec<Stmt>) -> Vec<Stmt> {
        let members = self.inst.serial_members(owner);
        let mut out = Vec::new();
        for m in members.iter().filter(|m| !m.write_only) {
            let k = self.key_local(m, prologue);
            let (value_slot, pre) = match Self::field_accessor(m) {
                Some(acc) => (self.member_slot(owner, obj, &acc), Vec::new()),
                None => {
                    let Access::Prop { read, .. } = &m.access else {
                        continue;
                    };
                    match read {
                        Some(acc @ Accessor::Field { .. }) => {
                            (self.member_slot(owner, obj, acc), Vec::new())
                        }
                        Some(Accessor::Method(r)) => {
                            let t = self.b.local("P", m.ty);
                            let call = self.getter_call(owner, obj, *r, m.ty);
                            (
                                Some(Slot {
                                    place: self.b.place(t),
                                    ty: m.ty,
                                }),
                                vec![self.b.assign(self.b.place(t), call)],
                            )
                        }
                        _ => continue,
                    }
                }
            };
            let Some(vs) = value_slot else { continue };
            let name = self.io_call("WriteName", vec![CallArg::Value(self.b.var(k))]);
            let mut stmts = pre;
            let mut write = vec![self.b.expr_stmt(name)];
            write.extend(self.write_value(&vs, m.as_ordinal));
            let block = self.b.g.block(write);
            // `[SerialOmitDefault]` / `Options.OmitDefaults` (4.5)
            let equal = self.b.g.key(
                KeyOp::Equals,
                vec![
                    read_place_in(&self.b.g, &self.b.vars, &vs.place, vs.ty),
                    self.b.default(vs.ty),
                ],
            );
            let omit = if m.omit {
                equal
            } else {
                let opt = self.gen_call("OmitDefaults", vec![self.io()]);
                self.b.g.and_all(opt, vec![equal])
            };
            stmts.push(self.b.if_else(vec![(self.b.g.not(omit), block)], None));
            out.extend(stmts);
        }
        out
    }

    /// A property's getter called on `obj`.
    fn getter_call(&self, owner: Ty, obj: &Slot, r: RoutineId, ty: Ty) -> Expr {
        let (arg, dispatch) = match owner {
            Ty::Record(id) => (
                CallArg::Temp(read_place_in(&self.b.g, &self.b.vars, &obj.place, obj.ty)),
                self.inst.accessor_dispatch(id, r),
            ),
            Ty::Class(id) => (
                CallArg::Value(read_place_in(&self.b.g, &self.b.vars, &obj.place, obj.ty)),
                self.inst.accessor_dispatch(id, r),
            ),
            _ => unreachable!("members are of records and classes"),
        };
        self.b.g.expr(
            ExprKind::Call {
                routine: r,
                args: vec![arg],
                dispatch,
            },
            ty,
        )
    }

    /// The statements reading the members of `obj` (`owner`): `BeginObject`, the keys matched
    /// in a loop, the missing `[Required]` members (4.4–4.6). `type_key`: the key of
    /// `[SerialSubtypes]` read and skipped.
    fn read_members(
        &mut self,
        owner: Ty,
        obj: &Slot,
        type_key: Option<String>,
        prologue: &mut Vec<Stmt>,
    ) -> Vec<Stmt> {
        let members = self.inst.serial_members(owner);
        let deny = match owner {
            Ty::Record(id) | Ty::Class(id) => {
                let mut ids = vec![id];
                if let Ty::Class(c) = owner {
                    ids = self.inst.types.class_chain(c);
                }
                ids.iter()
                    .any(|i| self.inst.type_attr(*i, "denyunknownkeys"))
            }
            _ => false,
        };
        let name = self.b.local("Name", Ty::String);
        let path = self.b.local("Path", Ty::String);
        let mut branches: Vec<(Expr, Stmt)> = Vec::new();
        let mut missing = Vec::new();
        for m in members.iter() {
            if m.write_only {
                // Its key is unknown (4.3)
                continue;
            }
            let k = self.key_local(m, prologue);
            let key_is = self.gen_call(
                "KeyIs",
                vec![
                    self.io(),
                    CallArg::Value(self.b.var(name)),
                    CallArg::Value(self.b.var(k)),
                ],
            );
            if m.read_only {
                let skip = self.io_call("Skip", vec![]);
                branches.push((key_is, self.b.expr_stmt(skip)));
                continue;
            }
            let mut stmts = Vec::new();
            if m.required {
                let seen = self.b.local("Seen", Ty::Boolean);
                prologue.push(self.b.assign(self.b.place(seen), self.b.g.boolean(false)));
                stmts.push(self.b.assign(self.b.place(seen), self.b.g.boolean(true)));
                let call = self.gen_call(
                    "Missing",
                    vec![
                        self.io(),
                        CallArg::Value(self.b.var(path)),
                        CallArg::Value(self.b.var(k)),
                    ],
                );
                missing.push(self.b.if_else(
                    vec![(self.b.g.not(self.b.var(seen)), self.b.expr_stmt(call))],
                    None,
                ));
            }
            match Self::field_accessor(m) {
                Some(acc) => {
                    if let Some(s) = self.member_slot(owner, obj, &acc) {
                        stmts.extend(self.read_value(&s, m.as_ordinal));
                    }
                }
                None => {
                    let Access::Prop { read, write } = &m.access else {
                        continue;
                    };
                    match write {
                        Some(acc @ Accessor::Field { .. }) => {
                            if let Some(s) = self.member_slot(owner, obj, acc) {
                                stmts.extend(self.read_value(&s, m.as_ordinal));
                            }
                        }
                        Some(Accessor::Method(w)) => {
                            // Read into a copy of the value it has, then written back (8.4)
                            let t = self.b.local("P", m.ty);
                            let current = match read {
                                Some(acc @ Accessor::Field { .. }) => {
                                    self.member_slot(owner, obj, acc).map(|s| {
                                        read_place_in(&self.b.g, &self.b.vars, &s.place, s.ty)
                                    })
                                }
                                Some(Accessor::Method(r)) => {
                                    Some(self.getter_call(owner, obj, *r, m.ty))
                                }
                                _ => None,
                            }
                            .unwrap_or_else(|| self.b.default(m.ty));
                            stmts.push(self.b.assign(self.b.place(t), current));
                            let ts = Slot {
                                place: self.b.place(t),
                                ty: m.ty,
                            };
                            stmts.extend(self.read_value(&ts, m.as_ordinal));
                            let (recv, dispatch) = match owner {
                                Ty::Record(id) => (
                                    CallArg::Ref {
                                        place: obj.place.clone(),
                                        is_out: false,
                                    },
                                    self.inst.accessor_dispatch(id, *w),
                                ),
                                Ty::Class(id) => (
                                    CallArg::Value(read_place_in(
                                        &self.b.g,
                                        &self.b.vars,
                                        &obj.place,
                                        obj.ty,
                                    )),
                                    self.inst.accessor_dispatch(id, *w),
                                ),
                                _ => unreachable!("members are of records and classes"),
                            };
                            let set = self.b.g.expr(
                                ExprKind::Call {
                                    routine: *w,
                                    args: vec![recv, CallArg::Value(self.b.var(t))],
                                    dispatch,
                                },
                                Ty::Error,
                            );
                            stmts.push(self.b.expr_stmt(set));
                        }
                        _ => {}
                    }
                }
            }
            branches.push((key_is, self.b.g.block(stmts)));
        }
        if let Some(key) = type_key {
            let key_is = self.gen_call(
                "KeyIs",
                vec![
                    self.io(),
                    CallArg::Value(self.b.var(name)),
                    CallArg::Value(self.b.str(&key)),
                ],
            );
            let skip = self.io_call("Skip", vec![]);
            branches.push((key_is, self.b.expr_stmt(skip)));
        }
        let unknown = self.gen_call(
            "UnknownKey",
            vec![
                self.io(),
                CallArg::Value(self.b.var(name)),
                CallArg::Value(self.b.g.boolean(deny)),
            ],
        );
        let dispatch = if branches.is_empty() {
            self.b.expr_stmt(unknown)
        } else {
            self.b.if_else(branches, Some(self.b.expr_stmt(unknown)))
        };
        let next = self.io_call("NextName", vec![self.out(name)]);
        let begin = self.io_call("BeginObject", vec![]);
        let mut body = Vec::new();
        // The place of the object is read only for the errors of missing members: reading
        // `Path` builds its text
        if !missing.is_empty() {
            let cur_path = self.io_prop("Path");
            body.push(self.b.assign(self.b.place(path), cur_path));
        }
        body.push(self.b.while_do(next, dispatch));
        body.extend(missing);
        vec![self.b.if_else(vec![(begin, self.b.g.block(body))], None)]
    }

    /// The name of a type in `BeginObject` and in the messages (`TPair<string,Integer>`).
    fn type_name(&self, ty: Ty) -> String {
        self.inst.types.name(ty).replace(", ", ",")
    }

    /// The body of `SerialWrite<T>`.
    fn write_body(&mut self, ty: Ty) -> Vec<Stmt> {
        let v = Slot {
            place: self.b.place(1),
            ty,
        };
        let kind = self.inst.serial_kind(ty);
        if !kind.compound() {
            return self.write_value(&v, false);
        }
        let mut prologue = Vec::new();
        let body = match kind {
            Kind::Record => {
                let begin = self.io_call(
                    "BeginObject",
                    vec![CallArg::Value(self.b.str(&self.type_name(ty)))],
                );
                let mut s = vec![self.b.expr_stmt(begin)];
                s.extend(self.write_members(ty, &v, &mut prologue));
                let end = self.io_call("EndObject", vec![]);
                s.push(self.b.expr_stmt(end));
                s
            }
            Kind::Class(id) => self.write_class(id, &mut prologue),
            Kind::StaticArray => {
                let (index, lo, hi, elem) = self
                    .inst
                    .types
                    .array(self.inst.types.root(ty))
                    .expect("a static array");
                let i = self.b.local("I", index);
                let begin =
                    self.io_call("BeginArray", vec![CallArg::Value(self.b.int(hi - lo + 1))]);
                let es = Slot {
                    place: Place::Elem {
                        base: Box::new(v.place.clone()),
                        index: Box::new(self.b.var(i)),
                        ty: elem,
                        span: self.b.g.span,
                    },
                    ty: elem,
                };
                let w = self.write_value(&es, false);
                let end = self.io_call("EndArray", vec![]);
                vec![
                    self.b.expr_stmt(begin),
                    self.b.g.for_to(
                        i,
                        self.b.g.ordinal(lo, index),
                        self.b.g.ordinal(hi, index),
                        self.b.g.block(w),
                    ),
                    self.b.expr_stmt(end),
                ]
            }
            Kind::DynArray(elem) => self.write_array(&v, elem),
            Kind::List { elem, .. } => {
                let arr_ty = self.dyn_array_of(elem);
                let a = self.b.local("A", arr_ty);
                let id = class_id(ty);
                let (r, dispatch, _) = self
                    .inst
                    .named_method(id, "ToArray", 0)
                    .expect("a list has `ToArray`");
                let call = self.b.g.expr(
                    ExprKind::Call {
                        routine: r,
                        args: vec![CallArg::Value(self.b.var(1))],
                        dispatch,
                    },
                    arr_ty,
                );
                let a_slot = Slot {
                    place: self.b.place(a),
                    ty: arr_ty,
                };
                let mut s = vec![self.b.assign(self.b.place(a), call)];
                s.extend(self.write_array(&a_slot, elem));
                let null = self.io_call("WriteNull", vec![]);
                vec![self.b.if_else(
                    vec![(self.b.is_nil(self.b.var(1)), self.b.expr_stmt(null))],
                    Some(self.b.g.block(s)),
                )]
            }
            Kind::Dict { key, value, .. } => self.write_dict(ty, key, value),
            _ => unreachable!("compound kinds only"),
        };
        prologue.extend(body);
        prologue
    }

    /// The dynamic array type `TArray<elem>` (made by the work list's instantiations of the
    /// containers, so it exists).
    fn dyn_array_of(&mut self, elem: Ty) -> Ty {
        self.inst.types.dyn_array_of(elem)
    }

    fn write_array(&mut self, a: &Slot, elem: Ty) -> Vec<Stmt> {
        let i = self.b.local("I", Ty::Int64);
        let len = self
            .b
            .g
            .length(read_place_in(&self.b.g, &self.b.vars, &a.place, a.ty));
        let begin = self.io_call("BeginArray", vec![CallArg::Value(len)]);
        let es = Slot {
            place: Place::Elem {
                base: Box::new(a.place.clone()),
                index: Box::new(self.b.var(i)),
                ty: elem,
                span: self.b.g.span,
            },
            ty: elem,
        };
        let w = self.write_value(&es, false);
        let end = self.io_call("EndArray", vec![]);
        vec![
            self.b.expr_stmt(begin),
            self.b.g.for_to(
                i,
                self.b.int(0),
                self.b
                    .g
                    .high(read_place_in(&self.b.g, &self.b.vars, &a.place, a.ty)),
                self.b.g.block(w),
            ),
            self.b.expr_stmt(end),
        ]
    }

    /// The text of a dictionary's key (8.1): a string as it is, an integer in decimal, an
    /// enumeration value's name.
    fn key_text(&mut self, key: Expr, kty: Ty) -> Expr {
        match self.inst.serial_kind(kty) {
            Kind::Str => key,
            Kind::Enum { names, lo, hi } => {
                let as_ordinal = self.enum_as_ordinal(names);
                let text = self.inst.enum_names(names, lo, hi);
                let ord = self.ordinal(key);
                self.gen_call(
                    "EnumText",
                    vec![
                        CallArg::Value(ord),
                        CallArg::Value(self.b.str(&text)),
                        CallArg::Value(self.b.int(lo)),
                        CallArg::Value(self.b.g.boolean(as_ordinal)),
                    ],
                )
            }
            Kind::UInt64 => self.gen_call("UIntText", vec![CallArg::Value(key)]),
            _ => {
                let ord = self.ordinal(key);
                self.gen_call(
                    "EnumText",
                    vec![
                        CallArg::Value(ord),
                        CallArg::Value(self.b.str("")),
                        CallArg::Value(self.b.int(0)),
                        CallArg::Value(self.b.g.boolean(true)),
                    ],
                )
            }
        }
    }

    fn write_dict(&mut self, ty: Ty, key: Ty, value: Ty) -> Vec<Stmt> {
        let id = class_id(ty);
        let (r, dispatch, ret) = self
            .inst
            .named_method(id, "ToArray", 0)
            .expect("a dictionary has `ToArray`");
        let arr_ty = ret.expect("`ToArray` returns the pairs");
        let pair = self.inst.types.dyn_elem(arr_ty).expect("an array of pairs");
        let a = self.b.local("A", arr_ty);
        let i = self.b.local("I", Ty::Int64);
        let call = self.b.g.expr(
            ExprKind::Call {
                routine: r,
                args: vec![CallArg::Value(self.b.var(1))],
                dispatch,
            },
            arr_ty,
        );
        let fields = self.inst.types.fields(pair).to_vec();
        let elem = Place::Elem {
            base: Box::new(self.b.place(a)),
            index: Box::new(self.b.var(i)),
            ty: pair,
            span: self.b.g.span,
        };
        let field = |n: usize| Place::Field {
            base: Box::new(elem.clone()),
            index: n as u32,
            ty: fields[n].ty,
            name: fields[n].name.clone(),
        };
        let k = read_place_in(&self.b.g, &self.b.vars, &field(0), key);
        let text = self.key_text(k, key);
        let wn = self.io_call("WriteName", vec![CallArg::Value(text)]);
        let vs = Slot {
            place: field(1),
            ty: value,
        };
        let mut each = vec![self.b.expr_stmt(wn)];
        each.extend(self.write_value(&vs, false));
        let begin = self.io_call(
            "BeginObject",
            vec![CallArg::Value(self.b.str(&self.type_name(ty)))],
        );
        let end = self.io_call("EndObject", vec![]);
        let s = vec![
            self.b.assign(self.b.place(a), call),
            self.b.expr_stmt(begin),
            self.b.g.for_to(
                i,
                self.b.int(0),
                self.b.g.high(self.b.var(a)),
                self.b.g.block(each),
            ),
            self.b.expr_stmt(end),
        ];
        let null = self.io_call("WriteNull", vec![]);
        vec![self.b.if_else(
            vec![(self.b.is_nil(self.b.var(1)), self.b.expr_stmt(null))],
            Some(self.b.g.block(s)),
        )]
    }

    /// The classes a value of the static class `id` may be (8.3): itself unless abstract, then
    /// the classes of its `[SerialSubtypes]`; with the type key and each class's type name.
    fn subtypes(&self, id: TypeId) -> (Option<String>, Vec<(TypeId, String)>) {
        let span = self.inst.types.get(id).span;
        let unit = self.inst.type_unit(id).unwrap_or(u32::MAX);
        let listed: Vec<TypeId> = self
            .inst
            .attrs_of(unit, span)
            .iter()
            .filter(|(n, _)| n == "serialsubtypes")
            .flat_map(|(_, args)| args.iter())
            .filter_map(|a| match a {
                AttrArg::Class(c) => Some(*c),
                _ => None,
            })
            .collect();
        let has = self
            .inst
            .attrs_of(unit, span)
            .iter()
            .any(|(n, _)| n == "serialsubtypes");
        let type_name = |c: TypeId| {
            let cs = self.inst.types.get(c).span;
            let cu = self.inst.type_unit(c).unwrap_or(u32::MAX);
            self.inst
                .attr_str(cu, cs, "serialtypename")
                .unwrap_or_else(|| self.inst.types.name(Ty::Class(c)))
        };
        let mut out = Vec::new();
        if !self.inst.types.class_is_abstract(id) {
            out.push((id, type_name(id)));
        }
        for c in listed {
            if !out.iter().any(|(x, _)| *x == c) {
                out.push((c, type_name(c)));
            }
        }
        let key = has.then(|| {
            self.inst
                .attr_str(unit, span, "serialtypekey")
                .unwrap_or_else(|| "$type".to_string())
        });
        (key, out)
    }

    fn write_class(&mut self, id: TypeId, prologue: &mut Vec<Stmt>) -> Vec<Stmt> {
        let (key, classes) = self.subtypes(id);
        let mut branches = Vec::new();
        for (c, tn) in classes {
            let obj = self.b.local("O", Ty::Class(c));
            let cast = self.b.cast(self.b.var(1), c);
            let begin = self.io_call(
                "BeginObject",
                vec![CallArg::Value(self.b.str(&self.type_name(Ty::Class(c))))],
            );
            let mut s = vec![
                self.b.assign(self.b.place(obj), cast),
                self.b.expr_stmt(begin),
            ];
            if let Some(k) = &key {
                let wn = self.io_call("WriteName", vec![CallArg::Value(self.b.str(k))]);
                let ws = self.io_call("WriteString", vec![CallArg::Value(self.b.str(&tn))]);
                s.push(self.b.expr_stmt(wn));
                s.push(self.b.expr_stmt(ws));
            }
            let os = Slot {
                place: self.b.place(obj),
                ty: Ty::Class(c),
            };
            s.extend(self.write_members(Ty::Class(c), &os, prologue));
            let end = self.io_call("EndObject", vec![]);
            s.push(self.b.expr_stmt(end));
            branches.push((self.b.class_is(self.b.var(1), c), self.b.g.block(s)));
        }
        let class_name = self.b.g.expr(
            ExprKind::ClassName {
                base: Box::new(self.b.var(1)),
            },
            Ty::String,
        );
        let unlisted = self.gen_call(
            "Unlisted",
            vec![
                self.io(),
                CallArg::Value(class_name),
                CallArg::Value(self.b.str(&self.type_name(Ty::Class(id)))),
                CallArg::Value(self.b.g.boolean(key.is_some())),
            ],
        );
        let null = self.io_call("WriteNull", vec![]);
        let mut all = vec![(self.b.is_nil(self.b.var(1)), self.b.expr_stmt(null))];
        all.extend(branches);
        vec![self.b.if_else(all, Some(self.b.expr_stmt(unlisted)))]
    }

    /// The body of `SerialRead<T>`.
    fn read_body(&mut self, ty: Ty) -> Vec<Stmt> {
        let v = Slot {
            place: self.b.place(1),
            ty,
        };
        let kind = self.inst.serial_kind(ty);
        if !kind.compound() {
            return self.read_value(&v, false);
        }
        let mut prologue = Vec::new();
        let body = match kind {
            Kind::Record => self.read_members(ty, &v, None, &mut prologue),
            Kind::Class(id) => self.read_class(id, &mut prologue),
            Kind::StaticArray => {
                let (index, lo, hi, elem) = self
                    .inst
                    .types
                    .array(self.inst.types.root(ty))
                    .expect("a static array");
                let n = self.b.local("N", Ty::Int64);
                let len = hi - lo + 1;
                let idx = self.ordinal_value(
                    self.b.g.binary(
                        self.b.var(n),
                        BinOp::Add,
                        self.b.int(lo),
                        Calc::Int(Ty::Int64),
                        Ty::Int64,
                    ),
                    index,
                );
                let es = Slot {
                    place: Place::Elem {
                        base: Box::new(v.place.clone()),
                        index: Box::new(idx),
                        ty: elem,
                        span: self.b.g.span,
                    },
                    ty: elem,
                };
                let read = self.read_value(&es, false);
                let skip = self.io_call("Skip", vec![]);
                let fits = self.b.g.binary(
                    self.b.var(n),
                    BinOp::Lt,
                    self.b.int(len),
                    Calc::Int(Ty::Int64),
                    Ty::Boolean,
                );
                let inc = self.b.stmt(StmtKind::IncDec {
                    target: self.b.place(n),
                    target_ty: Ty::Int64,
                    delta: None,
                    negative: false,
                    calc: Ty::Int64,
                    checks: Checks {
                        overflow: false,
                        range: false,
                    },
                });
                let each = self.b.g.block(vec![
                    self.b.if_else(
                        vec![(fits, self.b.g.block(read))],
                        Some(self.b.expr_stmt(skip)),
                    ),
                    inc,
                ]);
                let next = self.io_call("NextElement", vec![]);
                let wrong = self.gen_call(
                    "WrongLength",
                    vec![
                        self.io(),
                        CallArg::Value(self.b.int(len)),
                        CallArg::Value(self.b.var(n)),
                    ],
                );
                let differs = self.b.g.binary(
                    self.b.var(n),
                    BinOp::Ne,
                    self.b.int(len),
                    Calc::Int(Ty::Int64),
                    Ty::Boolean,
                );
                let begin = self.io_call("BeginArray", vec![]);
                vec![self.b.if_else(
                    vec![(
                        begin,
                        self.b.g.block(vec![
                            self.b.assign(self.b.place(n), self.b.int(0)),
                            self.b.while_do(next, each),
                            self.b.if_else(vec![(differs, self.b.expr_stmt(wrong))], None),
                        ]),
                    )],
                    None,
                )]
            }
            Kind::DynArray(elem) => self.read_array(&v, elem, None),
            Kind::List { elem, owns, set } => self.read_list(ty, elem, owns, set),
            Kind::Dict { key, value, owns } => self.read_dict(ty, key, value, owns),
            _ => unreachable!("compound kinds only"),
        };
        prologue.extend(body);
        prologue
    }

    /// The elements of an array read into a new array (8.4), then put in `target`, or each
    /// added with `add` (a list's `Add`).
    fn read_array(
        &mut self,
        target: &Slot,
        elem: Ty,
        add: Option<(RoutineId, Dispatch)>,
    ) -> Vec<Stmt> {
        let arr_ty = self.dyn_array_of(elem);
        let a = self.b.local("A", arr_ty);
        let n = self.b.local("N", Ty::Int64);
        let e = self.b.local("E", elem);
        let es = Slot {
            place: self.b.place(e),
            ty: elem,
        };
        let mut each = vec![self.b.assign(self.b.place(e), self.b.default(elem))];
        each.extend(self.read_value(&es, false));
        match add {
            None => {
                let grow = self.b.g.binary(
                    self.b.var(n),
                    BinOp::Eq,
                    self.b.g.length(self.b.var(a)),
                    Calc::Int(Ty::Int64),
                    Ty::Boolean,
                );
                let bigger = self.b.g.binary(
                    self.b.g.binary(
                        self.b.var(n),
                        BinOp::Mul,
                        self.b.int(2),
                        Calc::Int(Ty::Int64),
                        Ty::Int64,
                    ),
                    BinOp::Add,
                    self.b.int(4),
                    Calc::Int(Ty::Int64),
                    Ty::Int64,
                );
                each.push(self.b.if_else(
                    vec![(
                        grow,
                        self.b.stmt(StmtKind::SetLength {
                            target: self.b.place(a),
                            lens: vec![bigger],
                        }),
                    )],
                    None,
                ));
                each.push(self.b.assign(
                    Place::Elem {
                        base: Box::new(self.b.place(a)),
                        index: Box::new(self.b.var(n)),
                        ty: elem,
                        span: self.b.g.span,
                    },
                    self.b.var(e),
                ));
            }
            Some((r, dispatch)) => {
                let call = self.b.g.expr(
                    ExprKind::Call {
                        routine: r,
                        args: vec![
                            CallArg::Value(read_place_in(
                                &self.b.g,
                                &self.b.vars,
                                &target.place,
                                target.ty,
                            )),
                            CallArg::Value(self.b.var(e)),
                        ],
                        dispatch,
                    },
                    Ty::Error,
                );
                each.push(self.b.expr_stmt(call));
            }
        }
        each.push(self.b.stmt(StmtKind::IncDec {
            target: self.b.place(n),
            target_ty: Ty::Int64,
            delta: None,
            negative: false,
            calc: Ty::Int64,
            checks: Checks {
                overflow: false,
                range: false,
            },
        }));
        let next = self.io_call("NextElement", vec![]);
        let begin = self.io_call("BeginArray", vec![]);
        let mut body = vec![
            self.b.assign(self.b.place(n), self.b.int(0)),
            self.b.while_do(next, self.b.g.block(each)),
        ];
        if add.is_none() {
            body.insert(
                0,
                self.b
                    .assign(self.b.place(a), self.b.g.constant(Const::Nil, arr_ty)),
            );
            body.push(self.b.stmt(StmtKind::SetLength {
                target: self.b.place(a),
                lens: vec![self.b.var(n)],
            }));
            body.push(self.b.assign(target.place.clone(), self.b.var(a)));
        }
        vec![self.b.if_else(vec![(begin, self.b.g.block(body))], None)]
    }

    /// Frees (a manually managed class) or releases the instance in `V` and sets it to `nil`.
    fn release(&self, class: TypeId) -> Vec<Stmt> {
        let mut out = Vec::new();
        if !self.inst.types.is_ref_counted_class(class) {
            out.push(self.b.stmt(StmtKind::FreeIfClass {
                value: self.b.var(1),
            }));
        }
        out.push(self.b.assign(
            self.b.place(1),
            self.b.g.constant(Const::Nil, Ty::Class(class)),
        ));
        out
    }

    /// `V` made again as an instance of `class` unless it already is one (8.4).
    fn renew(&mut self, class: TypeId, created: Expr) -> Stmt {
        let v_ty = self.b.vars[1].ty;
        let static_class = class_id(v_ty);
        let mut s = self.release(static_class);
        s.pop();
        s.push(self.b.assign(self.b.place(1), created));
        let fresh = self.b.g.binary(
            self.b.is_nil(self.b.var(1)),
            BinOp::Or,
            self.b.g.not(self.b.class_is(self.b.var(1), class)),
            Calc::Bool,
            Ty::Boolean,
        );
        self.b.if_else(vec![(fresh, self.b.g.block(s))], None)
    }

    /// `C.Create` (`AOwnsObjects` / `Ownerships` for the owning containers).
    fn create(&mut self, class: TypeId, args: Vec<Expr>) -> Expr {
        let ctor = if args.is_empty() {
            self.inst.plain_ctor(class).ok().flatten()
        } else {
            self.inst
                .named_method(class, "Create", args.len())
                .map(|(r, d, _)| {
                    (
                        r,
                        match d {
                            Dispatch::Virtual(k) => Dispatch::Virtual(k),
                            _ => Dispatch::Method,
                        },
                    )
                })
        };
        let after = self.inst.types.has_after_construction(class);
        let (ctor, dispatch) = match ctor {
            Some((r, d)) => (Some(r), d),
            None => (None, Dispatch::Method),
        };
        self.b.g.expr(
            ExprKind::New {
                class: Ty::Class(class),
                ctor,
                args: args.into_iter().map(CallArg::Value).collect(),
                after,
                of: None,
                dispatch,
            },
            Ty::Class(class),
        )
    }

    fn read_class(&mut self, id: TypeId, prologue: &mut Vec<Stmt>) -> Vec<Stmt> {
        let (key, classes) = self.subtypes(id);
        let null = self.io_call("TryReadNull", vec![]);
        let release = self.release(id);
        let mut reads = Vec::new();
        let sel = self.b.local("Sel", Ty::Int64);
        let mut select = Vec::new();
        if let Some(k) = &key {
            let tn = self.b.local("TypeName", Ty::String);
            let peek = self.io_call(
                "PeekObjectKey",
                vec![CallArg::Value(self.b.str(k)), self.out(tn)],
            );
            let mut branches = Vec::new();
            for (i, (_, n)) in classes.iter().enumerate() {
                let c = self.b.g.binary(
                    self.b.var(tn),
                    BinOp::Eq,
                    self.b.str(n),
                    Calc::Str,
                    Ty::Boolean,
                );
                branches.push((c, self.b.assign(self.b.place(sel), self.b.int(i as i128))));
            }
            let unknown = self.gen_call(
                "UnknownSubtype",
                vec![
                    self.io(),
                    CallArg::Value(self.b.var(tn)),
                    CallArg::Value(self.b.str(&self.type_name(Ty::Class(id)))),
                ],
            );
            let unknown = self
                .b
                .g
                .block(vec![self.b.expr_stmt(unknown), self.b.g.exit()]);
            let found = if branches.is_empty() {
                unknown
            } else {
                self.b.if_else(branches, Some(unknown))
            };
            let missing = if self.inst.types.class_is_abstract(id) {
                let m = self.gen_call(
                    "MissingTypeKey",
                    vec![
                        self.io(),
                        CallArg::Value(self.b.str(k)),
                        CallArg::Value(self.b.str(&self.type_name(Ty::Class(id)))),
                    ],
                );
                self.b.g.block(vec![self.b.expr_stmt(m), self.b.g.exit()])
            } else {
                self.b.assign(self.b.place(sel), self.b.int(0))
            };
            select.push(self.b.if_else(vec![(peek, found)], Some(missing)));
        } else {
            select.push(self.b.assign(self.b.place(sel), self.b.int(0)));
        }
        for (i, (c, _)) in classes.iter().enumerate() {
            let created = self.create(*c, Vec::new());
            let renew = self.renew(*c, created);
            let obj = self.b.local("O", Ty::Class(*c));
            let cast = self.b.cast(self.b.var(1), *c);
            let os = Slot {
                place: self.b.place(obj),
                ty: Ty::Class(*c),
            };
            let mut s = vec![renew, self.b.assign(self.b.place(obj), cast)];
            s.extend(self.read_members(Ty::Class(*c), &os, key.clone(), prologue));
            let is = self.b.g.binary(
                self.b.var(sel),
                BinOp::Eq,
                self.b.int(i as i128),
                Calc::Int(Ty::Int64),
                Ty::Boolean,
            );
            reads.push((is, self.b.g.block(s)));
        }
        let mut other = select;
        if !reads.is_empty() {
            other.push(self.b.if_else(reads, None));
        }
        vec![self.b.if_else(
            vec![(null, self.b.g.block(release))],
            Some(self.b.g.block(other)),
        )]
    }

    /// A list read (8.4): made again unless it is of its class, cleared, the elements added.
    fn read_list(&mut self, ty: Ty, elem: Ty, owns: bool, _set: bool) -> Vec<Stmt> {
        let id = class_id(ty);
        let null = self.io_call("TryReadNull", vec![]);
        let release = self.release(id);
        let args = if owns {
            vec![self.b.g.boolean(true)]
        } else {
            Vec::new()
        };
        let created = self.create(id, args);
        let renew = self.renew(id, created);
        let (clear, cd, _) = self
            .inst
            .named_method(id, "Clear", 0)
            .expect("a list has `Clear`");
        let clear = self.b.g.expr(
            ExprKind::Call {
                routine: clear,
                args: vec![CallArg::Value(self.b.var(1))],
                dispatch: cd,
            },
            Ty::Error,
        );
        let (add, ad, _) = self
            .inst
            .named_method(id, "Add", 1)
            .expect("a list has `Add`");
        let v = Slot {
            place: self.b.place(1),
            ty,
        };
        let mut s = vec![renew, self.b.expr_stmt(clear)];
        s.extend(self.read_array(&v, elem, Some((add, ad))));
        vec![self.b.if_else(
            vec![(null, self.b.g.block(release))],
            Some(self.b.g.block(s)),
        )]
    }

    fn read_dict(&mut self, ty: Ty, key: Ty, value: Ty, owns: bool) -> Vec<Stmt> {
        let id = class_id(ty);
        let null = self.io_call("TryReadNull", vec![]);
        let release = self.release(id);
        let args = if owns {
            // `[doOwnsValues]`
            let (r, _, _) = self
                .inst
                .named_method(id, "Create", 1)
                .expect("an owning dictionary's constructor");
            let set_ty = self.inst.routines[r.0 as usize].params[0].ty;
            let base = self.inst.types.set_base(set_ty).unwrap_or(Ty::Error);
            let ord = self
                .inst
                .types
                .enum_values(base)
                .iter()
                .find(|v| v.name.eq_ignore_ascii_case("doOwnsValues"))
                .map(|v| v.ord)
                .expect("`TDictionaryOwnership` has `doOwnsValues`");
            // The set `[doOwnsValues]`: the bit of its ordinal (`Const::Set`)
            vec![self.b.g.constant(Const::Set(vec![1u64 << ord]), set_ty)]
        } else {
            Vec::new()
        };
        let created = self.create(id, args);
        let renew = self.renew(id, created);
        let (clear, cd, _) = self
            .inst
            .named_method(id, "Clear", 0)
            .expect("a dictionary has `Clear`");
        let clear = self.b.g.expr(
            ExprKind::Call {
                routine: clear,
                args: vec![CallArg::Value(self.b.var(1))],
                dispatch: cd,
            },
            Ty::Error,
        );
        let (put, pd, _) = self
            .inst
            .named_method(id, "AddOrSetValue", 2)
            .expect("a dictionary has `AddOrSetValue`");
        let name = self.b.local("Name", Ty::String);
        let k = self.b.local("Key", key);
        let o = self.b.local("O", Ty::Int64);
        let u = self.b.local("U", Ty::UInt64);
        let e = self.b.local("E", value);
        let dict_name = self.type_name(ty);
        let key_ok = match self.inst.serial_kind(key) {
            Kind::Str => None,
            Kind::Enum { names, lo, hi } => {
                let text = self.inst.enum_names(names, lo, hi);
                let as_ordinal = self.enum_as_ordinal(names);
                Some(self.gen_call(
                    "DictKeyEnum",
                    vec![
                        self.io(),
                        CallArg::Value(self.b.var(name)),
                        CallArg::Value(self.b.str(&text)),
                        CallArg::Value(self.b.int(lo)),
                        CallArg::Value(self.b.int(hi)),
                        CallArg::Value(self.b.str(&dict_name)),
                        CallArg::Value(self.b.g.boolean(as_ordinal)),
                        self.out(o),
                    ],
                ))
            }
            Kind::Int { lo, hi } => Some(self.gen_call(
                "DictKeyInt",
                vec![
                    self.io(),
                    CallArg::Value(self.b.var(name)),
                    CallArg::Value(self.b.int(lo)),
                    CallArg::Value(self.b.int(hi)),
                    CallArg::Value(self.b.str(&dict_name)),
                    self.out(o),
                ],
            )),
            _ => Some(self.gen_call(
                "DictKeyUInt",
                vec![
                    self.io(),
                    CallArg::Value(self.b.var(name)),
                    CallArg::Value(self.b.str(&dict_name)),
                    self.out(u),
                ],
            )),
        };
        let set_key = match (key_ok.is_some(), self.inst.serial_kind(key)) {
            (false, _) => self.b.assign(self.b.place(k), self.b.var(name)),
            (true, Kind::UInt64) => self.b.assign(self.b.place(k), self.b.var(u)),
            (true, _) => self
                .b
                .assign(self.b.place(k), self.ordinal_value(self.b.var(o), key)),
        };
        let es = Slot {
            place: self.b.place(e),
            ty: value,
        };
        let mut each = vec![
            set_key,
            self.b.assign(self.b.place(e), self.b.default(value)),
        ];
        each.extend(self.read_value(&es, false));
        let call = self.b.g.expr(
            ExprKind::Call {
                routine: put,
                args: vec![
                    CallArg::Value(self.b.var(1)),
                    CallArg::Value(self.b.var(k)),
                    CallArg::Value(self.b.var(e)),
                ],
                dispatch: pd,
            },
            Ty::Error,
        );
        each.push(self.b.expr_stmt(call));
        let each = match key_ok {
            None => self.b.g.block(each),
            Some(ok) => self.b.if_else(vec![(ok, self.b.g.block(each))], None),
        };
        let next = self.io_call("NextName", vec![self.out(name)]);
        let begin = self.io_call("BeginObject", vec![]);
        let read = self
            .b
            .if_else(vec![(begin, self.b.while_do(next, each))], None);
        let s = vec![renew, self.b.expr_stmt(clear), read];
        vec![self.b.if_else(
            vec![(null, self.b.g.block(release))],
            Some(self.b.g.block(s)),
        )]
    }
}

/// The class of a class type.
fn class_id(ty: Ty) -> TypeId {
    match ty {
        Ty::Class(id) | Ty::Weak(id) => id,
        _ => unreachable!("a class type"),
    }
}

impl Inst<'_> {
    /// Whether `stub` is an instantiation of `SerialWrite<T>` / `SerialRead<T>`: (write, `T`).
    pub(super) fn serial_instance(&self, stub: RoutineId) -> Option<(bool, Ty)> {
        let names = self.inst.serial?;
        let (base, args) = self.inst.rinst.get(&stub)?;
        let write = if *base == names.write {
            true
        } else if *base == names.read {
            false
        } else {
            return None;
        };
        Some((write, *args.first()?))
    }

    /// The body of an instantiation of `SerialWrite<T>` / `SerialRead<T>` made from the rules
    /// in place of the generic body (`docs/spec/stdlib/Puy.Serialization/README.md` 7.1).
    /// Returns the routine made.
    pub(super) fn serial_body(&mut self, stub: RoutineId, write: bool, ty: Ty) -> Vec<RoutineId> {
        let names = self
            .inst
            .serial
            .expect("asked for an instantiation of `Puy.Serialization`");
        let info = &self.routines[stub.0 as usize];
        let span = info.name_span;
        // At the generic routine's declaration, in its unit and file
        let unit = info.unit;
        let params: Vec<_> = info.params.clone();
        let g = Gen { span };
        let vars = params
            .iter()
            .map(|p| g.decl(&p.name, p.ty, VarKind::Param(p.mode)))
            .collect();
        let mut m = Maker {
            inst: self,
            names,
            b: Body { g, vars },
            write,
            naming: None,
            format: None,
        };
        let body = if write {
            m.write_body(ty)
        } else {
            m.read_body(ty)
        };
        let Body { g, vars } = m.b;
        let name = self.routines[stub.0 as usize].name.clone();
        let mut h = g.routine(name, vars, 3, Ty::Error, body, unit);
        h.ret = None;
        let info = &mut self.routines[stub.0 as usize];
        info.hir = Some(Box::new(h));
        info.has_body = true;
        self.inst.order.push(stub);
        self.inst.rowner.insert(stub, stub);
        self.inst.serial_bodies.insert(stub);
        vec![stub]
    }
}

impl Inst<'_> {
    /// The body of an instantiation of `SerialRttiUseJson<T>`, `SerialLogUseJson<T>`
    /// (`TJsonDom.UseInRtti`) or `SerialRttiReadJson<T>` (`TJsonDom.ReadInRtti`) when the program
    /// has `Puy.Json`, nothing otherwise. `None` for any other routine.
    pub(super) fn serial_hooks_body(&mut self, stub: RoutineId) -> Option<Vec<RoutineId>> {
        let hooks = self.inst.serial_hooks?;
        let (base, _) = self.inst.rinst.get(&stub)?;
        let for_log = *base == hooks.log_routine;
        let target = if *base == hooks.read_routine {
            "ReadInRtti"
        } else if *base == hooks.routine || for_log {
            "UseInRtti"
        } else {
            return None;
        };
        if self.inst.serial_bodies.contains(&stub) {
            return Some(Vec::new());
        }
        let info = &self.routines[stub.0 as usize];
        let g = Gen {
            span: info.name_span,
        };
        let unit = info.unit;
        let mut body = Vec::new();
        if let Some(dom) = hooks.dom
            && let Some((r, _, _)) = self.named_method(dom, target, 0)
        {
            let call = g.expr(
                ExprKind::Call {
                    routine: r,
                    args: Vec::new(),
                    dispatch: Dispatch::Routine,
                },
                Ty::Error,
            );
            body.push(Stmt {
                kind: StmtKind::Expr(call),
                span: g.span,
            });
            if for_log {
                self.inst.log_json.push(stub);
            }
        }
        let name = self.routines[stub.0 as usize].name.clone();
        let mut h = g.routine(name, Vec::new(), 0, Ty::Error, body, unit);
        h.ret = None;
        let info = &mut self.routines[stub.0 as usize];
        info.hir = Some(Box::new(h));
        info.has_body = true;
        self.inst.order.push(stub);
        self.inst.rowner.insert(stub, stub);
        self.inst.serial_bodies.insert(stub);
        Some(vec![stub])
    }
}

/// Finds the declarations of `Puy.Serialization` the generated bodies use.
pub(super) fn find_names(
    types: &super::types::TypeTable,
    routines: &[super::RoutineInfo],
    unit_of: impl Fn(u32) -> bool,
) -> Option<SerialNames> {
    let find_routine = |name: &str| {
        routines.iter().position(|r| {
            r.name == name && !r.type_params.is_empty() && r.method_of.is_none() && unit_of(r.unit)
        })
    };
    let write = RoutineId(find_routine("SerialWrite")? as u32);
    let read = RoutineId(find_routine("SerialRead")? as u32);
    let find_type = |name: &str| {
        types
            .defs
            .iter()
            .position(|d| d.full_name.as_deref() == Some(name))
            .map(|i| TypeId(i as u32))
    };
    Some(SerialNames {
        write,
        read,
        writer: find_type("Puy.Serialization.TSerialWriter")?,
        reader: find_type("Puy.Serialization.TSerialReader")?,
        helpers: find_type("Puy.Serialization.TSerialGen")?,
        dom: find_type("Puy.Json.TJsonDom").zip(find_type("System.JSON.TJSONValue")),
    })
}

/// Finds `SerialRttiUseJson<T>`, `SerialRttiReadJson<T>`, `SerialLogUseJson<T>` and `TJsonDom`
/// (see [`SerialHooks`]).
pub(super) fn find_hooks(
    types: &super::types::TypeTable,
    routines: &[super::RoutineInfo],
    unit_of: impl Fn(u32) -> bool,
) -> Option<SerialHooks> {
    let find = |name: &str| {
        routines
            .iter()
            .position(|r| {
                r.name == name
                    && !r.type_params.is_empty()
                    && r.method_of.is_none()
                    && unit_of(r.unit)
            })
            .map(|i| RoutineId(i as u32))
    };
    let routine = find("SerialRttiUseJson")?;
    let read_routine = find("SerialRttiReadJson")?;
    let log_routine = find("SerialLogUseJson")?;
    let dom = types
        .defs
        .iter()
        .position(|d| d.full_name.as_deref() == Some("Puy.Json.TJsonDom"))
        .map(|i| TypeId(i as u32));
    Some(SerialHooks {
        routine,
        read_routine,
        log_routine,
        dom,
    })
}

/// The bodies put off that the conversions generated in `finish` call
/// (`deferred::analyze_deferred`): the methods of `TSerialGen`, and those of the containers in
/// the types a routine instantiation takes (the types converted are among them, as `TJson`'s
/// entries are generic routines), and those types (`values`; a member is compared with its default
/// value by its key equality). Only when the program has `SerialWrite`, but for the methods of
/// `TJsonDom`, which the bodies of the routines of [`SerialHooks`] call (also without the
/// conversions).
/// `used` tells the routines a body the walk reached refers to (`docs/spec/units.md` 6.1): the
/// routine instantiations no such body uses, and `TJsonDom` while those routines are unused, give
/// nothing.
pub(super) fn deferred_refs(
    state: &super::ModuleState,
    used: impl Fn(RoutineId) -> bool,
    seen: &mut HashSet<Ty>,
    out: &mut Vec<RoutineId>,
    values: &mut Vec<Ty>,
) {
    let (types, routines, parts, instances, by_type) = (
        &state.types,
        &state.routines,
        &state.parts,
        &state.instances,
        &state.deferred.by_type,
    );
    let in_unit = |u: u32| {
        parts
            .get(u as usize)
            .is_some_and(|p| p.name.eq_ignore_ascii_case("Puy.Serialization"))
    };
    let push_type = |id: TypeId, out: &mut Vec<RoutineId>| {
        if let Some(rs) = by_type.get(&id) {
            out.extend(rs.iter().copied());
        }
    };
    // `TJsonDom.UseInRtti` and `ReadInRtti`, which the bodies of the routines of `SerialHooks`
    // call, also without the conversions (`Puy.Logging` asks for the hooks alone)
    if let Some(dom) = find_hooks(types, routines, in_unit)
        .filter(|h| used(h.routine) || used(h.read_routine) || used(h.log_routine))
        .and_then(|h| h.dom)
        && seen.insert(Ty::Class(dom))
    {
        push_type(dom, out);
    }
    let Some(names) = find_names(types, routines, in_unit) else {
        return;
    };
    if seen.insert(Ty::Class(names.helpers)) {
        push_type(names.helpers, out);
    }
    let mut work: Vec<Ty> = instances
        .rinst
        .iter()
        .filter(|(r, _)| used(**r))
        .flat_map(|(_, (_, args))| args.iter().copied())
        .filter(|t| !types.has_param(*t))
        .collect();
    while let Some(t) = work.pop() {
        let t = types.root(t);
        if !seen.insert(t) {
            continue;
        }
        // Compared with its default value (`[SerialOmitDefault]`): its own `Equal`
        values.push(t);
        match t {
            Ty::Record(_) => {
                work.extend(types.fields(t).iter().map(|f| f.ty));
                if let Some((_, args)) = types.generic_key(class_or_record(t)) {
                    work.extend(args);
                }
            }
            Ty::Array(_) | Ty::DynArray(_) => work.extend(types.elem_of(t)),
            Ty::Class(id) => {
                for c in types.class_chain(id) {
                    if let Some((def, args)) = types.generic_key(c) {
                        let generic_collection =
                            types.get(def).full_name.as_deref().is_some_and(|n| {
                                super::instances::base_name(n)
                                    .starts_with("System.Generics.Collections.")
                            });
                        if generic_collection {
                            push_type(def, out);
                        }
                        work.extend(args);
                    }
                    if let TypeKind::Class { fields, .. } = &types.get(c).kind {
                        work.extend(fields.iter().map(|f| f.ty));
                    }
                }
            }
            _ => {}
        }
    }
}

fn class_or_record(t: Ty) -> TypeId {
    match t {
        Ty::Record(id) | Ty::Class(id) => id,
        _ => unreachable!("a record or a class"),
    }
}

/// The checks of the calls of `SerialWrite<T>` / `SerialRead<T>` outside the generated bodies
/// (`docs/spec/stdlib/Puy.Serialization/README.md` 7.2–7.4): `Shapes` a constant (E0713), `T`
/// and its members serializable (E0796), the names of the members distinct (E0797), the shapes
/// the format holds (E0798).
struct CallFinder<'a> {
    write: RoutineId,
    read: RoutineId,
    rinst: &'a HashMap<RoutineId, RoutineId>,
    found: Vec<FoundCall>,
}

/// A call found: (write, the instantiation, the shapes' constant, whether they are a constant,
/// the call's position).
type FoundCall = (bool, RoutineId, Option<Const>, bool, TextRange);

/// A type to check with the member names leading to it, the member's name position and unit,
/// and whether it is the top-level type.
type CheckItem = (Ty, Vec<String>, Option<(TextRange, u32)>, bool);

impl HirVisit for CallFinder<'_> {
    fn ty(&mut self, _t: &mut Ty) {}

    fn expr(&mut self, e: &mut Expr) {
        if let ExprKind::Call { routine, args, .. } = &e.kind
            && let Some(base) = self.rinst.get(routine)
            && (*base == self.write || *base == self.read)
        {
            let shapes = match args.get(2) {
                Some(CallArg::Value(x)) => x.value.clone(),
                _ => None,
            };
            let constant = shapes.is_some();
            self.found
                .push((*base == self.write, *routine, shapes, constant, e.span));
        }
    }
}

impl Inst<'_> {
    pub fn check_serial_calls(&mut self, roots: Vec<(&mut Routine, u32, FileId)>) {
        let Some(names) = self.inst.serial else {
            return;
        };
        let rinst: HashMap<RoutineId, RoutineId> =
            self.inst.rinst.iter().map(|(r, (b, _))| (*r, *b)).collect();
        let mut calls: Vec<(Option<RoutineId>, FileId, FoundCall)> = Vec::new();
        let n = self.routines.len();
        for i in 0..n {
            let r = RoutineId(i as u32);
            if self.inst.serial_bodies.contains(&r) || self.is_generic_routine(r) {
                continue;
            }
            let file = self.routines[i].file;
            let Some(mut h) = self.routines[i].hir.take() else {
                continue;
            };
            let mut f = CallFinder {
                write: names.write,
                read: names.read,
                rinst: &rinst,
                found: Vec::new(),
            };
            walk_routine(&mut h, &mut f);
            self.routines[i].hir = Some(h);
            calls.extend(f.found.into_iter().map(|c| (Some(r), file, c)));
        }
        for (h, _, file) in roots {
            let mut f = CallFinder {
                write: names.write,
                read: names.read,
                rinst: &rinst,
                found: Vec::new(),
            };
            walk_routine(h, &mut f);
            calls.extend(f.found.into_iter().map(|c| (None, file, c)));
        }
        let mut reported: HashSet<(Span, u16)> = HashSet::new();
        for (routine, file, (write, inst, shapes, constant, span)) in calls {
            let origin = routine.and_then(|r| {
                let ri = self.inst.rowner.get(&r).copied().unwrap_or(r);
                self.inst.rorigin.get(&ri).copied()
            });
            let at = origin.unwrap_or(Span::new(file, span));
            if !constant {
                if reported.insert((at, 713)) {
                    let d = Diagnostic::error(
                        Code::E(713),
                        "constant expression required",
                        Stage::Sema,
                    )
                    .with_primary(Span::new(file, span), "");
                    self.diags.push(d);
                }
                continue;
            }
            let Some((_, ty)) = self.serial_instance(inst) else {
                continue;
            };
            let shapes = match shapes {
                Some(Const::Set(w)) => w.first().copied().unwrap_or(0),
                _ => 0,
            };
            let format = self.format_name(routine);
            self.check_serial_type(ty, write, shapes, &format, at, &mut reported);
        }
    }

    /// The name of the format of the unit whose code calls `SerialWrite` / `SerialRead` (E0798).
    fn format_name(&self, routine: Option<RoutineId>) -> String {
        let Some(r) = routine else {
            return "this format".into();
        };
        let r = self.inst.rinst.get(&r).map_or(r, |(b, _)| *b);
        let r = self.inst.source.get(&r).copied().unwrap_or(r);
        let owner = self.routines[r.0 as usize]
            .method_of
            .and_then(|c| self.types.get(c).full_name.clone())
            .unwrap_or_default();
        match owner.as_str() {
            o if o.starts_with("Puy.Json.") => "JSON",
            o if o.starts_with("Puy.Toml.") => "TOML",
            o if o.starts_with("Puy.Csv.") => "CSV",
            o if o.starts_with("Puy.DotEnv.") => ".env",
            o if o.starts_with("Puy.Xml.") => "XML",
            o if o.starts_with("Puy.Yaml.") => "YAML",
            o if o.starts_with("Puy.CommandLine.") => "command line",
            _ => "this format",
        }
        .into()
    }

    /// E0796, E0797 and E0798 of the type `ty` and the types of its members, reported at `at`
    /// once each.
    fn check_serial_type(
        &mut self,
        ty: Ty,
        write: bool,
        shapes: u64,
        format: &str,
        at: Span,
        reported: &mut HashSet<(Span, u16)>,
    ) {
        const NESTED: u64 = 1;
        const ARRAY: u64 = 2;
        const MAP: u64 = 4;
        const NULL: u64 = 8;
        const JSON: u64 = 16;
        // Not a shape: the command line holds arrays of single values, not sets
        const SET_ON_COMMAND_LINE: u64 = 1 << 32;
        // (type, the path of member names, the member's span and unit, top level)
        let mut work: Vec<CheckItem> = vec![(ty, Vec::new(), None, true)];
        let mut seen: HashSet<Ty> = HashSet::new();
        let top_name = self.types.name(ty);
        while let Some((t, path, member, top)) = work.pop() {
            let kind = self.serial_kind(t);
            // E0798: the shapes the format holds
            let need = match &kind {
                Kind::Record if !top => Some((NESTED, "is a nested object")),
                Kind::Class(_) if !top && shapes & NESTED == 0 => {
                    Some((NESTED, "is a nested object"))
                }
                Kind::Class(_) if !top => Some((NULL, "can be null")),
                Kind::Set { .. } if format == "command line" => {
                    Some((SET_ON_COMMAND_LINE, "is a set"))
                }
                Kind::StaticArray | Kind::DynArray(_) | Kind::Set { .. } | Kind::List { .. } => {
                    Some((ARRAY, "is an array"))
                }
                Kind::Dict { .. } => Some((MAP, "is a map")),
                Kind::Nullable(_) => Some((NULL, "can be null")),
                Kind::JsonValue => Some((JSON, "is a JSON value")),
                _ => None,
            };
            if let Some((bit, what)) = need
                && shapes & bit == 0
            {
                if reported.insert((at, 798)) {
                    let mut d = Diagnostic::error(
                        Code::E(798),
                        format!("{format} cannot hold `{top_name}`"),
                        Stage::Sema,
                    )
                    .with_primary(at, "");
                    if let Some((s, u)) = member {
                        let file = self.inst.unit_files.get(u as usize).copied();
                        if let Some(f) = file {
                            d = d
                                .with_secondary(Span::new(f, s), "declared here")
                                .with_note(format!(
                                    "`{}` {what}",
                                    path.last().cloned().unwrap_or_default()
                                ));
                        }
                    }
                    self.diags.push(d);
                }
                continue;
            }
            if let Kind::Bad = &kind {
                if reported.insert((at, 796)) {
                    let mut d = Diagnostic::error(
                        Code::E(796),
                        format!(
                            "type `{top_name}` cannot be {}",
                            if write { "serialized" } else { "deserialized" }
                        ),
                        Stage::Sema,
                    )
                    .with_primary(at, "");
                    if let Some((s, u)) = member
                        && let Some(f) = self.inst.unit_files.get(u as usize).copied()
                    {
                        d = d
                            .with_secondary(Span::new(f, s), "declared here")
                            .with_note(format!(
                                "`{}` has type `{}`, which cannot be serialized",
                                path.last().cloned().unwrap_or_default(),
                                self.types.name(t)
                            ));
                        if path.len() > 1 {
                            d = d.with_note(format!("via `{top_name}.{}`", path.join(".")));
                        }
                        d = d.with_note("mark the member with [SerialIgnore] to skip it");
                    }
                    self.diags.push(d);
                }
                continue;
            }
            if let Kind::JsonValue = kind {
                continue;
            }
            if !seen.insert(t) {
                continue;
            }
            let mut push = |inner: Ty| work.push((inner, path.clone(), member, false));
            match kind {
                Kind::Nullable(e) | Kind::DynArray(e) => push(e),
                Kind::Set { .. } => {}
                Kind::StaticArray => {
                    if let Some((_, _, _, e)) = self.types.array(self.types.root(t)) {
                        push(e);
                    }
                }
                Kind::List { elem, .. } => push(elem),
                Kind::Dict { key, value, .. } => {
                    match self.serial_kind(key) {
                        Kind::Str | Kind::Int { .. } | Kind::UInt64 | Kind::Enum { .. } => {}
                        _ => {
                            if reported.insert((at, 796)) {
                                let d = Diagnostic::error(
                                    Code::E(796),
                                    format!("type `{top_name}` cannot be {}", if write { "serialized" } else { "deserialized" }),
                                    Stage::Sema,
                                )
                                .with_primary(at, "")
                                .with_note(format!("the keys of `{}` are not strings, integers or enumeration values", self.types.name(t)));
                                self.diags.push(d);
                            }
                        }
                    }
                    push(value);
                }
                Kind::Record | Kind::Class(_) => {
                    let mut classes = vec![t];
                    if let Kind::Class(id) = kind {
                        if !write && self.plain_ctor(id).is_err() && reported.insert((at, 796)) {
                            let mut d = Diagnostic::error(
                                Code::E(796),
                                format!("type `{top_name}` cannot be deserialized"),
                                Stage::Sema,
                            )
                            .with_primary(at, "");
                            if let Some(u) = self.type_unit(id)
                                && let Some(f) = self.inst.unit_files.get(u as usize).copied()
                            {
                                d = d
                                    .with_secondary(
                                        Span::new(f, self.types.get(id).span),
                                        "declared here",
                                    )
                                    .with_note(format!(
                                        "`{}` has no visible constructor without parameters",
                                        self.types.name(t)
                                    ));
                            }
                            self.diags.push(d);
                        }
                        let (_, subs) = self.subtypes_of(id);
                        classes.extend(subs.into_iter().filter(|c| *c != id).map(Ty::Class));
                    }
                    for c in classes {
                        self.check_names(c, at, reported);
                        for m in self.serial_members(c) {
                            let mut p = path.clone();
                            p.push(m.name.clone());
                            work.push((m.ty, p, Some((m.span, m.unit)), false));
                        }
                    }
                }
                _ => {}
            }
        }
    }

    /// The classes of `[SerialSubtypes]` of a class.
    fn subtypes_of(&self, id: TypeId) -> (bool, Vec<TypeId>) {
        let span = self.types.get(id).span;
        let unit = self.type_unit(id).unwrap_or(u32::MAX);
        let attrs = self.attrs_of(unit, span);
        let has = attrs.iter().any(|(n, _)| n == "serialsubtypes");
        let list = attrs
            .iter()
            .filter(|(n, _)| n == "serialsubtypes")
            .flat_map(|(_, a)| a.iter())
            .filter_map(|a| match a {
                AttrArg::Class(c) => Some(*c),
                _ => None,
            })
            .collect();
        (has, list)
    }

    /// E0797 for two members of a type written with the same key in a format (4.2).
    fn check_names(&mut self, ty: Ty, at: Span, reported: &mut HashSet<(Span, u16)>) {
        let members = self.serial_members(ty);
        let type_key = match ty {
            Ty::Class(id) => {
                let (has, _) = self.subtypes_of(id);
                let span = self.types.get(id).span;
                let unit = self.type_unit(id).unwrap_or(u32::MAX);
                has.then(|| {
                    self.attr_str(unit, span, "serialtypekey")
                        .unwrap_or_else(|| "$type".into())
                })
            }
            _ => None,
        };
        // Each format with an attribute of its own, and one without (-1)
        let formats = FORMAT_NAMES.iter().map(|(_, f)| *f).chain([-1]);
        for format in formats {
            for naming in 0..5usize {
                let mut keys: Vec<(String, &Member)> = Vec::new();
                for m in &members {
                    let key = m
                        .formats
                        .iter()
                        .find(|(f, _)| *f == format)
                        .map(|(_, n)| n.clone())
                        .unwrap_or_else(|| match &m.key {
                            Key::Fixed(s) => s.clone(),
                            Key::Choose(v) => v[naming].clone(),
                        });
                    let dup = keys
                        .iter()
                        .find(|(k, _)| *k == key)
                        .map(|(_, o)| (*o).clone());
                    let clash_type_key = type_key.as_deref() == Some(key.as_str());
                    if (dup.is_some() || clash_type_key)
                        && reported.insert((Span::new(FileId(u32::MAX), m.span), 797))
                    {
                        let file = self.inst.unit_files.get(m.unit as usize).copied();
                        let mut d = Diagnostic::error(
                            Code::E(797),
                            format!(
                                "invalid serialization attribute: two members of `{}` are serialized as {}",
                                self.types.name(ty),
                                quoted(&key)
                            ),
                            Stage::Sema,
                        );
                        d = match file {
                            Some(f) => d.with_primary(Span::new(f, m.span), ""),
                            None => d.with_primary(at, ""),
                        };
                        if let (Some(o), Some(f)) = (dup, file) {
                            d = d.with_secondary(Span::new(f, o.span), "declared here");
                        }
                        self.diags.push(d);
                        return;
                    }
                    keys.push((key, m));
                }
            }
        }
    }
}

/// A key as a JSON string in a message.
fn quoted(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

impl super::Sema<'_, '_> {
    /// E0797 of an attribute of `Puy.Serialization` where it is written
    /// (`docs/spec/stdlib/Puy.Serialization/README.md` 4.1, 7.4): `name` the attribute class's
    /// name without `Attribute` in lowercase, `decl` the declaration, `at` the attribute's name,
    /// `args` its arguments.
    pub(super) fn check_serial_attribute(
        &mut self,
        name: &str,
        decl: &crate::syntax::SyntaxNode,
        at: TextRange,
        args: &[Expr],
    ) {
        use crate::syntax::SyntaxKind as K;
        if !ATTRIBUTES.contains(&name) {
            return;
        }
        let names = super::attrs::decl_names(decl);
        let first = names.first().copied();
        let unit = self.unit_index;
        // The type declared, or the member and its type
        let declared = first.and_then(|n| {
            self.types.defs.iter().position(|d| {
                d.span == n
                    && match &d.kind {
                        TypeKind::Record { unit: u, .. } | TypeKind::Class { unit: u, .. } => {
                            *u == Some(unit)
                        }
                        TypeKind::Enum { .. } => true,
                        _ => false,
                    }
            })
        });
        let member = first.and_then(|n| self.member_at(n));
        let site = match decl.kind() {
            K::TYPE_DECL => match declared.map(|i| &self.types.defs[i].kind) {
                Some(TypeKind::Record { .. }) => "a record type",
                Some(TypeKind::Class { .. }) => "a class type",
                Some(TypeKind::Enum { .. }) => "an enumeration type",
                _ => "a type",
            },
            K::FIELD_DECL => "a field",
            K::PROPERTY_DECL => "a property",
            K::METHOD_DECL | K::ROUTINE_HEADER_DECL => "a method",
            K::ROUTINE_DECL => "a routine",
            K::PARAM_GROUP => "a parameter",
            _ => "a variable",
        };
        let allowed: &[&str] = match name {
            "serialomitdefault" => &["a field", "a property", "a record type", "a class type"],
            "serialnaming" => &["a record type", "a class type", "an enumeration type"],
            "denyunknownkeys" => &["a record type", "a class type"],
            "serialsubtypes" | "serialtypekey" | "serialtypename" => &["a class type"],
            "serialasordinal" => &["an enumeration type", "a field", "a property"],
            _ => &["a field", "a property"],
        };
        let shown = attribute_name(name);
        let fail = |s: &mut Self, msg: String| {
            let d = Diagnostic::error(
                Code::E(797),
                format!("invalid serialization attribute: {msg}"),
                Stage::Sema,
            )
            .with_primary(s.span(at), "");
            s.push(d);
        };
        if !allowed.contains(&site) {
            fail(self, format!("`[{shown}]` cannot be applied to {site}"));
            return;
        }
        let str_arg = || match args.first().and_then(|a| a.value.as_ref()) {
            Some(Const::Str(s)) => Some(String::from_utf16_lossy(s)),
            _ => None,
        };
        let is_name = matches!(name, "serialname" | "serialtypekey" | "serialtypename")
            || FORMAT_NAMES.iter().any(|(a, _)| *a == name);
        match name {
            _ if is_name && str_arg().is_some_and(|s| s.is_empty()) => {
                fail(self, "the name must not be empty".into());
            }
            "serialasordinal" if site != "an enumeration type" => {
                let ty = member.map(|(t, _)| self.types.root(t));
                let ok = match ty {
                    Some(Ty::Enum(_) | Ty::Set(_) | Ty::BigSet(_)) => true,
                    Some(t @ Ty::Subrange(_)) => {
                        matches!(self.types.root(self.types.base(t)), Ty::Enum(_))
                    }
                    Some(_) => false,
                    None => true,
                };
                if !ok {
                    fail(
                        self,
                        "`[SerialAsOrdinal]` requires an enumeration or set type".into(),
                    );
                }
            }
            "required" if member.is_some_and(|(_, read_only)| read_only) => {
                fail(
                    self,
                    "`[Required]` cannot be applied to a read-only property".into(),
                );
            }
            "serialtypekey" => {
                let listed = decl
                    .children()
                    .filter(|n| n.kind() == K::ATTRIBUTE_LIST)
                    .flat_map(|l| l.children().filter(|n| n.kind() == K::ATTRIBUTE))
                    .filter_map(
                        <crate::syntax::ast::Attribute as crate::syntax::ast::AstNode>::cast,
                    )
                    .filter_map(|a| a.name())
                    .any(|q| {
                        let t = q.text().to_ascii_lowercase();
                        t == "serialsubtypes" || t == "serialsubtypesattribute"
                    });
                if !listed {
                    fail(self, "`[SerialTypeKey]` requires `[SerialSubtypes]`".into());
                }
            }
            "serialsubtypes" => {
                let Some(base) = declared.map(|i| TypeId(i as u32)) else {
                    return;
                };
                let mut seen: Vec<TypeId> = Vec::new();
                for a in args {
                    let ExprKind::ClassRefValue(c) = a.kind else {
                        continue;
                    };
                    let cname = self.types.name(Ty::Class(c));
                    let bname = self.types.name(Ty::Class(base));
                    if c == base || !self.types.is_descendant(c, base) {
                        fail(self, format!("`{cname}` is not a descendant of `{bname}`"));
                        return;
                    }
                    if seen.contains(&c) {
                        fail(self, format!("`{cname}` is listed twice"));
                        return;
                    }
                    seen.push(c);
                }
            }
            _ => {}
        }
    }

    /// The field or property declared at the name `at`: its type, and whether it is a
    /// read-only property.
    fn member_at(&self, at: TextRange) -> Option<(Ty, bool)> {
        for d in &self.types.defs {
            let (fields, props): (Vec<(TextRange, Ty)>, &[ClassProperty]) = match &d.kind {
                TypeKind::Record {
                    fields,
                    properties,
                    unit,
                    ..
                } if *unit == Some(self.unit_index) => {
                    (fields.iter().map(|f| (f.span, f.ty)).collect(), properties)
                }
                TypeKind::Class {
                    fields,
                    properties,
                    unit,
                    ..
                } if *unit == Some(self.unit_index) => {
                    (fields.iter().map(|f| (f.span, f.ty)).collect(), properties)
                }
                _ => continue,
            };
            if let Some((_, t)) = fields.iter().find(|(s, _)| *s == at) {
                return Some((*t, false));
            }
            if let Some(p) = props.iter().find(|p| p.span == at) {
                return Some((p.ty, p.write.is_none()));
            }
        }
        None
    }
}

/// The name of an attribute as written in a message (`SerialSubtypes`).
fn attribute_name(lower: &str) -> &'static str {
    match lower {
        "serialname" => "SerialName",
        "jsonname" => "JsonName",
        "tomlname" => "TomlName",
        "csvname" => "CsvName",
        "envname" => "EnvName",
        "xmlname" => "XmlName",
        "yamlname" => "YamlName",
        "serialignore" => "SerialIgnore",
        "required" => "Required",
        "serialomitdefault" => "SerialOmitDefault",
        "serialnaming" => "SerialNaming",
        "denyunknownkeys" => "DenyUnknownKeys",
        "serialsubtypes" => "SerialSubtypes",
        "serialtypekey" => "SerialTypeKey",
        "serialtypename" => "SerialTypeName",
        _ => "SerialAsOrdinal",
    }
}

impl Inst<'_> {
    /// E0797 for two classes of a `[SerialSubtypes]` with the same type name (7.4), for every
    /// class with the attribute, whether it is converted or not.
    pub fn check_subtype_names(&mut self) {
        let mut found: Vec<(TypeId, u32)> = Vec::new();
        for ((unit, span), attrs) in &self.inst.serial_attrs {
            if !attrs.iter().any(|(n, _)| n == "serialsubtypes") {
                continue;
            }
            if let Some(i) = self.types.defs.iter().position(|d| {
                d.span == *span
                    && matches!(&d.kind, TypeKind::Class { unit: u, .. } if *u == Some(*unit))
            }) {
                found.push((TypeId(i as u32), *unit));
            }
        }
        found.sort_by_key(|(t, _)| t.0);
        for (id, unit) in found {
            let (_, listed) = self.subtypes_of(id);
            let mut classes = Vec::new();
            if !self.types.class_is_abstract(id) {
                classes.push(id);
            }
            for c in listed {
                // Twice is reported where the attribute is written
                if !classes.contains(&c) {
                    classes.push(c);
                }
            }
            let mut names: Vec<String> = Vec::new();
            for c in classes {
                let cs = self.types.get(c).span;
                let cu = self.type_unit(c).unwrap_or(u32::MAX);
                let n = self
                    .attr_str(cu, cs, "serialtypename")
                    .unwrap_or_else(|| self.types.name(Ty::Class(c)));
                if names.contains(&n) {
                    let Some(f) = self.inst.unit_files.get(unit as usize).copied() else {
                        break;
                    };
                    let d = Diagnostic::error(
                        Code::E(797),
                        format!(
                            "invalid serialization attribute: two subtypes of `{}` use the type name {}",
                            self.types.name(Ty::Class(id)),
                            quoted(&n)
                        ),
                        Stage::Sema,
                    )
                    .with_primary(Span::new(f, self.types.get(id).span), "");
                    self.diags.push(d);
                    break;
                }
                names.push(n);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::naming_variants;

    /// The table of `docs/spec/stdlib/Puy.Serialization/README.md` 4.2: the compiler's naming
    /// rules match the ones `TSerialRules.ConvertName` follows.
    #[test]
    fn naming_table() {
        let rows = [
            (
                "UserName",
                "userName",
                "user_name",
                "user-name",
                "USER_NAME",
            ),
            (
                "userName",
                "userName",
                "user_name",
                "user-name",
                "USER_NAME",
            ),
            (
                "HTTPServer",
                "httpServer",
                "http_server",
                "http-server",
                "HTTP_SERVER",
            ),
            ("UserID", "userId", "user_id", "user-id", "USER_ID"),
            ("UserIDs", "userIds", "user_ids", "user-ids", "USER_IDS"),
            (
                "Item2Name",
                "item2Name",
                "item2_name",
                "item2-name",
                "ITEM2_NAME",
            ),
            (
                "Base64URL",
                "base64Url",
                "base64_url",
                "base64-url",
                "BASE64_URL",
            ),
            (
                "IPv4Address",
                "iPv4Address",
                "i_pv4_address",
                "i-pv4-address",
                "I_PV4_ADDRESS",
            ),
            ("X", "x", "x", "x", "X"),
            (
                "user_name",
                "userName",
                "user_name",
                "user-name",
                "USER_NAME",
            ),
            ("__Total_", "total", "total", "total", "TOTAL"),
            (
                "DatabaseURL",
                "databaseUrl",
                "database_url",
                "database-url",
                "DATABASE_URL",
            ),
        ];
        for (name, camel, snake, kebab, upper) in rows {
            let v = naming_variants(name);
            assert_eq!(
                [&v[1], &v[2], &v[3], &v[4]],
                [camel, snake, kebab, upper],
                "{name}"
            );
        }
    }
}
