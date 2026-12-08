//! The bodies of the methods of the standard library's types that the analysis puts off until
//! some body the program reaches uses them (`docs/spec/units.md` 6.1,
//! `docs/spec/stdlib/System/README.md` chapter 2).
//!
//! A unit of the standard library declares many methods a program does not use. Their headings
//! are checked where they are declared, as any other's; their bodies wait. When every file is
//! analyzed, a work list walks the bodies the program reaches: `<main>`, `<init>`, `<fini>`, the
//! user's routines, and the routines of the standard library (and the generic bodies) a walked
//! body refers to (a call, a routine value, a method pointer, a key equality). It analyzes, in the
//! context of their own file, the bodies put off those refer to, those of the virtual method
//! tables and interface tables of the classes reached, and all those of the types an
//! instantiation reached, a key equality or a generated equality takes as a value (whose bodies
//! the analysis makes later, in `finish`), until no new one is referred to.
//!
//! A class is reached when a walked body names it (as a type, in `is` / `as`, as a class
//! reference), when the VM or an extension makes its instances, when it is a type argument or
//! the instantiation of a generic definition a walked generic body names, when its descendant
//! is, and through the type information the walked bodies may ask for (`docs/spec/rtti.md` 1.2,
//! 1.3). A body none of these refers to is never analyzed and has no function: no entry of the
//! module reaches it (6.1).
//!
//! The user's units and programs are always analyzed whole: whether a method is used does not
//! change their diagnostics.

use std::collections::{HashMap, HashSet};

use super::hir::{KeyOp, RoutineId};
use super::hirwalk::{HirVisit, walk_routine};
use super::types::{IntfEntry, Ty, TypeId, TypeKind, VmtEntry};
use super::*;

/// A method body put off (the arguments of [`Sema::routine_body`]).
pub(super) struct Deferred {
    decl: ast::RoutineDecl,
    id: RoutineId,
    heading: Vec<ParamInfo>,
    ret: Option<Ty>,
    name_text: String,
    name_range: TextRange,
    lower: String,
    self_class: Option<TypeId>,
}

/// What a file's analysis knows that the analysis of its bodies needs: its names and the units
/// it uses (the state of [`Sema`] that is the file's own, as opposed to the module's).
pub(super) struct FileCtx {
    global_scope: Vec<(String, GSym)>,
    sysutils: SysUtils,
    uses_fix: UsesFix,
    script_top_vars: Vec<(String, TextRange)>,
    script_all_top_vars: Vec<(String, TextRange)>,
    is_script: bool,
    anon_self: HashMap<RoutineId, TextRange>,
    site_routines: HashMap<RoutineSite, (u32, RoutineId)>,
    unit_name_span: Option<TextRange>,
    program_name: String,
    lexical_outer: HashMap<TypeId, TypeId>,
    generic_helpers: HashSet<TypeId>,
    overload_picks: HashMap<TextRange, Option<RoutineId>>,
    used_units: Vec<UsedUnit>,
    is_unit: bool,
    sysutils_item: Option<TextRange>,
    generic_types: Vec<generics::GenericTypeName>,
    explicit_sets: HashMap<TextSize, (RoutineId, Vec<RoutineId>)>,
    comma_comparisons: Vec<TextRange>,
}

impl FileCtx {
    /// The state of a file whose analysis starts.
    pub(super) fn new(input: &SemaInput<'_>) -> Self {
        Self {
            global_scope: Vec::new(),
            sysutils: SysUtils::NotUsed,
            uses_fix: UsesFix::compute(input.root, input.bytes),
            script_top_vars: Vec::new(),
            script_all_top_vars: Vec::new(),
            is_script: false,
            anon_self: HashMap::new(),
            site_routines: HashMap::new(),
            unit_name_span: None,
            program_name: String::new(),
            lexical_outer: HashMap::new(),
            generic_helpers: HashSet::new(),
            overload_picks: HashMap::new(),
            used_units: Vec::new(),
            is_unit: false,
            sysutils_item: None,
            generic_types: Vec::new(),
            explicit_sets: HashMap::new(),
            comma_comparisons: Vec::new(),
        }
    }
}

/// A file whose analysis put off some bodies.
pub(super) struct Suspended {
    file: FileId,
    ctx: FileCtx,
    bodies: Vec<Option<Deferred>>,
}

/// The bodies put off by the files analyzed so far.
#[derive(Default)]
pub(super) struct DeferredBodies {
    /// By the unit (`ModuleState::units`) that declares them.
    files: HashMap<u32, Suspended>,
    /// Where each body put off and not yet analyzed is: its unit and its place in the unit's.
    pending: HashMap<RoutineId, (u32, usize)>,
    /// The bodies put off of each type.
    pub(super) by_type: HashMap<TypeId, Vec<RoutineId>>,
    /// [`analyze_deferred`] has run.
    analyzed: bool,
    /// Every body put off is analyzed, used or not (`ModuleState::analyze_all_put_off`).
    pub(super) all: bool,
    /// What the work list reached, for the bodies of the instantiations made in `finish`
    /// (`Inst::instantiate_bodies`); `None` when it did not run or reached everything.
    pub(super) reach: Option<WorkReach>,
}

/// The routines and instantiations the work list of [`analyze_deferred`] reached: the bodies of
/// the instantiations' methods made in `finish` start from these (`docs/spec/units.md` 6.1).
pub(super) struct WorkReach {
    /// By routine (`ModuleState::routines` when the work list ended): whether it had a body the
    /// work list did not walk. A routine made later, or given its body later, is not in it.
    pub(super) unwalked: Vec<bool>,
    /// By instantiation (`TypeTable::instances` when the work list ended): whether a body may
    /// make or name it. An instantiation made later is reached (a body made names it).
    pub(super) instances: Vec<bool>,
}

impl WorkReach {
    /// Whether the body of `r` is not walked by the work list (its references are not used).
    pub(super) fn unwalked(&self, r: RoutineId) -> bool {
        self.unwalked.get(r.0 as usize).copied().unwrap_or(false)
    }

    /// Whether the instantiation at `k` in `TypeTable::instances` may be made or named.
    pub(super) fn instance(&self, k: usize) -> bool {
        self.instances.get(k).copied().unwrap_or(true)
    }
}

impl DeferredBodies {
    /// Whether the body of `r` was put off and is not analyzed.
    pub(super) fn is_pending(&self, r: RoutineId) -> bool {
        self.pending.contains_key(&r)
    }

    /// Whether the work list has had its turn: `finish` comes after [`analyze_deferred`], or a
    /// body some routine uses is left without a function.
    pub(super) fn ready_to_finish(&self) -> bool {
        self.analyzed || self.pending.is_empty()
    }
}

impl<'a, 's> Sema<'a, 's> {
    /// The analysis of a file: `ctx` is the file's own state, the rest is `state`'s.
    pub(super) fn new(
        input: &'a SemaInput<'a>,
        sink: &'s mut DiagnosticSink,
        state: &mut ModuleState,
        unit_index: u32,
        ctx: FileCtx,
    ) -> Self {
        Sema {
            input,
            sink,
            globals: std::mem::take(&mut state.globals),
            exit_code: state.exit_code,
            replace_flags: state.replace_flags,
            case_mapping: state.case_mapping,
            case_fold: state.case_fold,
            routines: std::mem::take(&mut state.routines),
            global_scope: ctx.global_scope,
            sysutils: ctx.sysutils,
            uses_fix: ctx.uses_fix,
            script_top_vars: ctx.script_top_vars,
            script_all_top_vars: ctx.script_all_top_vars,
            is_script: ctx.is_script,
            cur: None,
            outer: Vec::new(),
            allow_type_as_value: false,
            mismatch_shown: None,
            use_span: None,
            anon_self: ctx.anon_self,
            site_routines: ctx.site_routines,
            plan: std::mem::take(&mut state.plan),
            last_place_result: None,
            dry_run: 0,
            trial_exprs: Default::default(),
            next_ctx: 0,
            types: std::mem::take(&mut state.types),
            type_decls: std::mem::take(&mut state.type_decls),
            attr_uses: std::mem::take(&mut state.attrs),
            hints: std::mem::take(&mut state.hints),
            hint_state: Default::default(),
            unit_name_span: ctx.unit_name_span,
            program_name: ctx.program_name,
            pending_aliases: Vec::new(),
            pending_classes: Vec::new(),
            incomplete_classes: HashSet::new(),
            pending_impls: Vec::new(),
            attr_checks: Vec::new(),
            user_attrs: Vec::new(),
            test_attrs: Vec::new(),
            tests: Vec::new(),
            attr_defer: 0,
            equality_attrs: Default::default(),
            class_scopes: Vec::new(),
            lexical_outer: ctx.lexical_outer,
            generic_helpers: ctx.generic_helpers,
            overload_picks: ctx.overload_picks,
            unit_index,
            units: std::mem::take(&mut state.units),
            used_units: ctx.used_units,
            in_interface_part: false,
            is_unit: ctx.is_unit,
            sysutils_item: ctx.sysutils_item,
            generic_types: ctx.generic_types,
            generic_params: Vec::new(),
            cycle_check: Default::default(),
            routine_type_params: Vec::new(),
            explicit_sets: ctx.explicit_sets,
            comma_comparisons: ctx.comma_comparisons,
            param_scopes: Vec::new(),
            deferred_checks: None,
            instances: std::mem::take(&mut state.instances),
            typed_consts: std::mem::take(&mut state.typed_consts),
            explicit_consts: std::mem::take(&mut state.explicit_consts),
            res_strings: std::mem::take(&mut state.res_strings),
            texts: std::mem::take(&mut state.texts),
            key_param: state.key_param,
            system_helpers: state.system_helpers.clone(),
            wanted_helpers: Vec::new(),
            system_asks: state.system_asks.take(),
            const_elem: false,
            deferred: Vec::new(),
        }
    }

    /// The file's own state, taken out of the analysis (the inverse of [`Sema::new`]).
    fn take_ctx(&mut self) -> FileCtx {
        FileCtx {
            global_scope: std::mem::take(&mut self.global_scope),
            sysutils: self.sysutils.clone(),
            uses_fix: std::mem::replace(&mut self.uses_fix, UsesFix::empty()),
            script_top_vars: std::mem::take(&mut self.script_top_vars),
            script_all_top_vars: std::mem::take(&mut self.script_all_top_vars),
            is_script: self.is_script,
            anon_self: std::mem::take(&mut self.anon_self),
            site_routines: std::mem::take(&mut self.site_routines),
            unit_name_span: self.unit_name_span,
            program_name: std::mem::take(&mut self.program_name),
            lexical_outer: std::mem::take(&mut self.lexical_outer),
            generic_helpers: std::mem::take(&mut self.generic_helpers),
            overload_picks: std::mem::take(&mut self.overload_picks),
            used_units: std::mem::take(&mut self.used_units),
            is_unit: self.is_unit,
            sysutils_item: self.sysutils_item,
            generic_types: std::mem::take(&mut self.generic_types),
            explicit_sets: std::mem::take(&mut self.explicit_sets),
            comma_comparisons: std::mem::take(&mut self.comma_comparisons),
        }
    }

    /// Whether the body of the method `id` of `class`, declared at the top level of this file,
    /// waits until some analyzed body uses it: a method of a type of the standard library that
    /// is not generic (a generic body is checked once and copied into the instantiations that
    /// use it; `docs/spec/generics.md` 3.3).
    pub(super) fn defers_body(&self, id: RoutineId, class: Option<TypeId>) -> bool {
        let Some(c) = class else { return false };
        self.input.stdlib
            && self.cur.is_none()
            && self.routine_type_params.is_empty()
            && self.routines[id.0 as usize].type_params.is_empty()
            && !self.types.is_generic(c)
            && !self.generic_helpers.contains(&c)
            && self.lexical_outer_chain_not_generic(c)
    }

    /// Whether none of the types `c` is nested in is generic.
    fn lexical_outer_chain_not_generic(&self, c: TypeId) -> bool {
        let mut seen = vec![c];
        let mut cur = self.lexical_outer.get(&c).copied();
        while let Some(o) = cur {
            // A cycle cannot be declared; were one there, the body is analyzed in place (the
            // side that needs no work list)
            if seen.contains(&o) || self.types.is_generic(o) {
                return false;
            }
            seen.push(o);
            cur = self.lexical_outer.get(&o).copied();
        }
        true
    }

    /// Puts off the body of a method (see [`Sema::defers_body`]).
    #[allow(clippy::too_many_arguments)]
    pub(super) fn defer_body(
        &mut self,
        decl: &ast::RoutineDecl,
        id: RoutineId,
        heading: Vec<ParamInfo>,
        ret: Option<Ty>,
        name_text: String,
        name_range: TextRange,
        lower: String,
        self_class: Option<TypeId>,
    ) {
        if decl.body().is_none() {
            return;
        }
        self.routines[id.0 as usize].has_body = true;
        self.deferred.push(Deferred {
            decl: decl.clone(),
            id,
            heading,
            ret,
            name_text,
            name_range,
            lower,
            self_class,
        });
    }

    /// Keeps the bodies this file put off, with the file's state, in `state` (at the end of
    /// [`Sema::run`]).
    pub(super) fn suspend(&mut self, state: &mut ModuleState) {
        if self.deferred.is_empty() {
            return;
        }
        let unit = self.unit_index;
        let bodies = std::mem::take(&mut self.deferred);
        let d = &mut state.deferred;
        for (k, b) in bodies.iter().enumerate() {
            d.pending.insert(b.id, (unit, k));
            if let Some(c) = b.self_class {
                d.by_type.entry(c).or_default().push(b.id);
            }
        }
        let ctx = self.take_ctx();
        d.files.insert(
            unit,
            Suspended {
                file: self.input.file,
                ctx,
                bodies: bodies.into_iter().map(Some).collect(),
            },
        );
    }

    /// Analyzes `bodies`, put off by this (resumed) file.
    fn analyze_put_off(&mut self, bodies: Vec<Deferred>) {
        let first_diag = self.sink.len();
        for b in bodies {
            if let Some(span) = self.unit_name_span {
                self.push_hint_scope(self.span(span));
            }
            self.routine_body(
                &b.decl,
                b.id,
                b.heading,
                b.ret,
                b.name_text,
                b.name_range,
                b.lower,
                b.self_class,
            );
            if self.unit_name_span.is_some() {
                self.pop_hint_scope();
            }
        }
        self.report_hint_uses();
        self.label_anon_records(first_diag);
    }
}

/// Analyzes the bodies put off that the analyzed ones use, until none is left (see the module's
/// documentation). `inputs` are those of the analyzed files.
pub fn analyze_deferred(
    inputs: &[SemaInput<'_>],
    state: &mut ModuleState,
    sink: &mut DiagnosticSink,
) {
    state.deferred.analyzed = true;
    if state.deferred.pending.is_empty() {
        return;
    }
    let mut refs = Refs::default();
    // The bodies of the units and the program
    for u in &mut state.parts {
        for r in u.init.iter_mut().chain(u.fini.iter_mut()) {
            walk_routine(r, &mut refs);
        }
    }
    if let Some(m) = &mut state.main {
        walk_routine(m, &mut refs);
    }
    // The routines whose bodies were walked (a body put off is analyzed after routines made later)
    let mut scanned: Vec<bool> = Vec::new();
    let mut scanned_types = 0usize;
    let mut inst_done: Vec<bool> = Vec::new();
    let mut whole: HashSet<TypeId> = HashSet::new();
    let mut rtti_seen = super::invoke::RttiWants::default();
    let mut rtti_types = 0usize;
    let mut serial_seen: HashSet<Ty> = HashSet::new();
    let mut reached = Reached::default();
    let mut used = Used::default();
    loop {
        // The routines analyzed since the last round that a walked body refers to, those of the
        // user's units and programs, and the generic bodies (copied into the instantiations
        // later); until no new one is referred to
        loop {
            let n = state.routines.len();
            scanned.resize(n, false);
            used.mark(state, &refs.routines);
            while used.generic.len() < n {
                let r = &state.routines[used.generic.len()];
                let g = r.method_of.is_some_and(|c| state.types.is_generic(c))
                    || !r.type_params.is_empty()
                    || r.parent.is_some_and(|p| used.generic[p.0 as usize]);
                used.generic.push(g);
            }
            let hirs: Vec<usize> = (0..n)
                .filter(|&i| {
                    let r = &state.routines[i];
                    !scanned[i]
                        && r.hir.is_some()
                        && (used.used[i]
                            || (!used.generic[i] && !state.parts[r.unit as usize].stdlib))
                })
                .collect();
            if hirs.is_empty() {
                break;
            }
            for i in hirs {
                let mut h = state.routines[i].hir.take().expect("collected with a body");
                walk_routine(&mut h, &mut refs);
                state.routines[i].hir = Some(h);
                scanned[i] = true;
            }
        }
        // The classes the analyzed bodies name, those the VM and the extensions make, the
        // instantiations' (`docs/spec/units.md` 6.1)
        reached.all |= state.deferred.all;
        if refs.wants.names && !reached.names {
            // The types of the user's package are found by name (`docs/spec/rtti.md` 1.3)
            reached.names = true;
            for d in &state.type_decls {
                let part = &state.parts[d.unit as usize];
                if !part.stdlib && part.extension.is_none() {
                    reached.ty(&state.types, d.ty);
                }
            }
        }
        for g in std::mem::take(&mut refs.globals) {
            reached.ty(&state.types, state.globals[g.0 as usize].ty);
        }
        for ty in std::mem::take(&mut refs.tys) {
            reached.ty(&state.types, ty);
        }
        for id in std::mem::take(&mut refs.classes) {
            reached.class(&state.types, id);
        }
        if reached.all && !reached.all_seen {
            reached.all_seen = true;
            scanned_types = 0;
        }
        for t in scanned_types..state.types.defs.len() {
            let id = TypeId(t as u32);
            if reached.all || made_elsewhere(state, id) {
                reached.class(&state.types, id);
            }
        }
        scanned_types = state.types.defs.len();
        // The methods `System.Rtti` calls by name and the attributes' constructors
        // (`docs/spec/rtti.md` 1.5), once a body analyzed uses the built-ins that call them
        let wants = refs.wants;
        if wants != rtti_seen {
            rtti_seen = wants;
            rtti_types = 0;
            if wants.attrs {
                refs.routines
                    .extend(state.attrs.iter().filter_map(|a| a.ctor));
            }
        }
        for t in rtti_types..state.types.defs.len() {
            for (_, _, m) in super::invoke::invoked_methods(&state.types, TypeId(t as u32), wants) {
                refs.routines.extend(m.routine);
            }
        }
        rtti_types = state.types.defs.len();
        for (c, _, _) in &state.instances.generated_equals {
            refs.values.push(Ty::Class(*c));
        }
        for (c, _, _) in &state.instances.generated_value_eq {
            refs.values.push(Ty::Class(*c));
            for (_, f) in state.types.class_fields(*c) {
                refs.values.push(f.ty);
            }
        }
        // What the conversions generated in `finish` call (`serial.rs`)
        used.mark(state, &refs.routines);
        super::serial::deferred_refs(
            state,
            |r| used.used.get(r.0 as usize).copied().unwrap_or(false),
            &mut serial_seen,
            &mut refs.routines,
            &mut refs.values,
        );
        if refs.wants.members && !reached.members {
            reached.members = true;
            // The attribute classes the member tables list
            let names: HashSet<&str> = state.attrs.iter().map(|a| a.class.as_str()).collect();
            if !names.is_empty() {
                let classes: Vec<TypeId> = (0..state.types.defs.len())
                    .map(|k| TypeId(k as u32))
                    .filter(|&id| {
                        let def = state.types.get(id);
                        matches!(def.kind, TypeKind::Class { .. })
                            && def.full_name.as_deref().is_some_and(|n| names.contains(n))
                    })
                    .collect();
                for c in classes {
                    reached.class(&state.types, c);
                }
            }
        }
        // The instantiations reached and their type arguments (their bodies, made later, use
        // them), the types of key equalities and generated equalities, and the types the
        // members name, until no new type is reached
        loop {
            let before = reached.visited.len();
            inst_done.resize(state.types.instances.len(), false);
            for (k, inst) in state.types.instances.iter().enumerate() {
                if !inst_done[k] && reached.has_instance(inst) {
                    inst_done[k] = true;
                    refs.values.extend(inst.args.iter().copied());
                    match state.types.get(inst.id).kind {
                        TypeKind::Class { .. } => reached.class(&state.types, inst.id),
                        TypeKind::Record { .. } => reached.ty(&state.types, Ty::Record(inst.id)),
                        TypeKind::Interface { .. } => reached.ty(&state.types, Ty::Intf(inst.id)),
                        _ => {}
                    }
                }
            }
            for ty in std::mem::take(&mut refs.values) {
                value_types(
                    &state.types,
                    ty,
                    &mut whole,
                    &mut refs.routines,
                    &state.deferred,
                    &mut reached,
                );
            }
            if reached.members {
                reached.close_members(&state.types, &state.routines);
            }
            if reached.visited.len() == before {
                break;
            }
        }
        // The tables of the classes reached (the types of the instantiations, the classes whose
        // equality the analysis generates are among them; `docs/spec/equality.md` 3.3, 3.4)
        while let Some(c) = reached.work.pop() {
            if let TypeKind::Class { vmt, intfs, .. } = &state.types.get(c).kind {
                for e in vmt {
                    if let VmtEntry::Func(r) = e {
                        refs.routines.push(*r);
                    }
                }
                for i in intfs {
                    for e in &i.entries {
                        if let IntfEntry::Func(r) = e {
                            refs.routines.push(*r);
                        }
                    }
                }
            }
        }
        if state.deferred.all {
            refs.routines.extend(state.deferred.pending.keys().copied());
        }
        used.mark(state, &refs.routines);
        used.seen = 0;
        // The bodies to analyze in this round, by unit and in the order they were put off
        let mut want: Vec<(u32, usize)> = std::mem::take(&mut refs.routines)
            .into_iter()
            .filter_map(|r| state.deferred.pending.remove(&r))
            .collect();
        if want.is_empty() {
            // A body already analyzed referred to only now is walked in the next round
            let more = (0..state.routines.len()).any(|i| {
                used.used.get(i).copied().unwrap_or(false)
                    && !scanned.get(i).copied().unwrap_or(false)
                    && state.routines[i].hir.is_some()
            });
            if !more {
                break;
            }
            continue;
        }
        want.sort_unstable();
        let mut k = 0;
        while k < want.len() {
            let unit = want[k].0;
            let mut bodies = Vec::new();
            while k < want.len() && want[k].0 == unit {
                let s = state
                    .deferred
                    .files
                    .get_mut(&unit)
                    .expect("a body put off is kept with its file");
                bodies.push(s.bodies[want[k].1].take().expect("analyzed once"));
                k += 1;
            }
            let mut s = state
                .deferred
                .files
                .remove(&unit)
                .expect("a body put off is kept with its file");
            let input = inputs
                .iter()
                .find(|i| i.file == s.file)
                .expect("the input of each analyzed file is given");
            let ctx = std::mem::replace(&mut s.ctx, FileCtx::new(input));
            let mut sema = Sema::new(input, sink, state, unit, ctx);
            sema.analyze_put_off(bodies);
            s.ctx = sema.take_ctx();
            sema.put_back(state);
            state.deferred.files.insert(unit, s);
        }
    }
    // What the bodies of the instantiations made in `finish` start from: every routine walked
    // and every instantiation reached, unless every body put off was analyzed
    if !reached.all {
        let unwalked = (0..state.routines.len())
            .map(|i| state.routines[i].hir.is_some() && !scanned.get(i).copied().unwrap_or(false))
            .collect();
        let instances = state
            .types
            .instances
            .iter()
            .map(|inst| reached.has_instance(inst))
            .collect();
        state.deferred.reach = Some(WorkReach {
            unwalked,
            instances,
        });
    }
}

/// The types whose bodies put off are all analyzed when a value of `ty` is a type argument or is
/// compared by a key equality or a generated equality: the records, classes (with their
/// ancestors) and interfaces in it, with their fields' (the analysis makes the bodies that use
/// their methods later).
fn value_types(
    types: &super::types::TypeTable,
    ty: Ty,
    seen: &mut HashSet<TypeId>,
    out: &mut Vec<RoutineId>,
    deferred: &DeferredBodies,
    reached: &mut Reached,
) {
    let mut work = vec![ty];
    while let Some(ty) = work.pop() {
        let id = match ty {
            Ty::Record(t) | Ty::Class(t) | Ty::Intf(t) => t,
            Ty::Array(_) | Ty::DynArray(_) | Ty::OpenArray(_) => {
                if let Some(e) = types.elem_of(ty) {
                    work.push(e);
                }
                continue;
            }
            _ => continue,
        };
        if !seen.insert(id) {
            continue;
        }
        // A class's ancestors too: an ancestor's own operators give its default order
        // (`LessThan`; `docs/spec/collections.md` 10.2), and its fields are compared
        let owners = match ty {
            Ty::Class(c) => {
                // Its instances may be made by the bodies made later
                reached.class(types, c);
                types.class_chain(c)
            }
            _ => vec![id],
        };
        for o in owners {
            if let Some(rs) = deferred.by_type.get(&o) {
                out.extend(rs.iter().copied());
            }
        }
        if matches!(ty, Ty::Record(_)) {
            work.extend(types.fields(ty).iter().map(|f| f.ty));
        }
    }
}

/// The routines a walked body refers to (`docs/spec/units.md` 6.1): the routines of the standard
/// library that are not generic are walked only once used.
#[derive(Default)]
struct Used {
    used: Vec<bool>,
    /// Whether each routine is generic or nested in one.
    generic: Vec<bool>,
    /// The refs of the round marked so far.
    seen: usize,
}

impl Used {
    /// Marks the routines of `refs` from the last marked on, and those they are nested in.
    fn mark(&mut self, state: &ModuleState, refs: &[RoutineId]) {
        let routines = &state.routines;
        if self.used.len() < routines.len() {
            self.used.resize(routines.len(), false);
        }
        let mut work: Vec<RoutineId> = refs[self.seen.min(refs.len())..].to_vec();
        self.seen = refs.len();
        while let Some(c) = work.pop() {
            let i = c.0 as usize;
            if i >= self.used.len() || self.used[i] {
                continue;
            }
            self.used[i] = true;
            work.extend(routines[i].parent);
            // The generic body an instantiation's is copied from
            if let Some((def, _)) = state.instances.stubs.get(&c) {
                work.push(*def);
            }
            if let Some((def, _)) = state.instances.rinst.get(&c) {
                work.push(*def);
            }
        }
    }
}

/// Whether instances of `id` may be made without an analyzed body naming the class
/// (`docs/spec/units.md` 6.1): a class of an extension unit, an exception class the VM or an
/// extension raises by name (`bytecode::STDLIB_EXCEPTIONS`).
fn made_elsewhere(state: &ModuleState, id: TypeId) -> bool {
    let types = &state.types;
    let TypeKind::Class { unit, .. } = &types.get(id).kind else {
        return false;
    };
    if unit.is_some_and(|u| {
        state
            .parts
            .get(u as usize)
            .is_some_and(|p| p.extension.is_some())
    }) {
        return true;
    }
    types.is_exception_class(id)
        && crate::bytecode::STDLIB_EXCEPTIONS.contains(&types.full_name(Ty::Class(id)).as_str())
}

/// The classes whose instances a program may make (`docs/spec/units.md` 6.1): their virtual
/// method tables and interface tables are the entries of the work list.
#[derive(Default)]
struct Reached {
    /// The classes reached, with their ancestors.
    classes: HashSet<TypeId>,
    /// The other types whose parts were followed (records, interfaces, arrays, procedural types).
    others: HashSet<TypeId>,
    /// The classes reached whose tables are still to be read.
    work: Vec<TypeId>,
    /// The generic definitions a generic body names (with type parameters as its arguments):
    /// every instantiation of them may be made by the bodies made from it later.
    defs: HashSet<TypeId>,
    /// Every body put off is analyzed (`DeferredBodies::all`): every class is reached.
    all: bool,
    /// The classes declared before `all` was set were reached too.
    all_seen: bool,
    /// The types whose parts were followed, in order (for the members, once they count).
    visited: Vec<Ty>,
    /// The members of `visited` up to this one were followed.
    members_done: usize,
    /// A body may return the members (`docs/spec/rtti.md` 1.3): the types the members of a
    /// type reached name may have type information, and their classes go into the type section.
    members: bool,
    /// A body may find types by name (`docs/spec/rtti.md` 1.3): the types of the user's package
    /// were reached.
    names: bool,
}

impl Reached {
    /// The class `id` and its ancestors (nothing for another type), with the types of its type
    /// arguments.
    fn class(&mut self, types: &super::types::TypeTable, id: TypeId) {
        let mut more = Vec::new();
        self.add_class(types, id, &mut more);
        for ty in more {
            self.ty(types, ty);
        }
    }

    fn add_class(&mut self, types: &super::types::TypeTable, id: TypeId, more: &mut Vec<Ty>) {
        let mut cur = Some(id);
        while let Some(c) = cur {
            if !matches!(types.get(c).kind, TypeKind::Class { .. }) || !self.classes.insert(c) {
                return;
            }
            self.work.push(c);
            self.visited.push(Ty::Class(c));
            self.generic_parts(types, Ty::Class(c), more);
            cur = types.parent(c);
        }
    }

    /// The classes in `ty` and in the types it is made of: the type information of a type
    /// follows the same parts (`docs/spec/rtti.md` 1.2), and a record's fields, an extension
    /// function's result.
    fn ty(&mut self, types: &super::types::TypeTable, ty: Ty) {
        let mut work = vec![ty];
        while let Some(ty) = work.pop() {
            match types.root(ty) {
                Ty::Class(c) | Ty::Weak(c) => self.add_class(types, c, &mut work),
                Ty::ClassRef(r) => {
                    if let TypeKind::ClassRef { class } = types.get(r).kind {
                        self.add_class(types, class, &mut work);
                    }
                }
                t @ (Ty::Record(id) | Ty::Intf(id)) => {
                    if !self.others.insert(id) {
                        continue;
                    }
                    self.visited.push(t);
                    self.generic_parts(types, t, &mut work);
                    if matches!(t, Ty::Record(_)) {
                        work.extend(types.fields(t).iter().map(|f| f.ty));
                    }
                }
                t @ (Ty::Array(id) | Ty::DynArray(id) | Ty::OpenArray(id))
                    if self.others.insert(id) =>
                {
                    self.generic_parts(types, t, &mut work);
                    work.extend(types.elem_of(t));
                }
                t @ (Ty::Proc(id) | Ty::Callable(id)) => {
                    if !self.others.insert(id) {
                        continue;
                    }
                    self.generic_parts(types, t, &mut work);
                    if let Some((_, params, ret)) = types.proc_sig(t) {
                        work.extend(params.iter().map(|p| p.ty));
                        work.extend(ret);
                    }
                }
                _ => {}
            }
        }
    }
}

impl Reached {
    /// The type arguments of the instantiation `t` (into `more`), and the generic definition a
    /// generic body names.
    fn generic_parts(&mut self, types: &super::types::TypeTable, t: Ty, more: &mut Vec<Ty>) {
        let Some(id) = t.type_id() else { return };
        if types.is_generic(id) {
            self.defs.insert(id);
        }
        if let Some(&k) = types.instance_index.get(&id) {
            let inst = &types.instances[k];
            more.extend(inst.args.iter().copied());
            if types.has_param(t) {
                self.defs.insert(inst.def);
            }
        }
    }

    /// Whether the instantiation `inst` is reached: named by a type reached, or one of its
    /// generic definition's that a generic body names (`defs`).
    fn has_instance(&self, inst: &super::types::Instance) -> bool {
        self.classes.contains(&inst.id)
            || self.others.contains(&inst.id)
            || self.defs.contains(&inst.def)
    }

    /// Follows the types the members of the types reached name (`docs/spec/rtti.md` 1.3): of
    /// the fields, properties, parameters and results, until no new one is reached.
    fn close_members(&mut self, types: &super::types::TypeTable, routines: &[RoutineInfo]) {
        while self.members_done < self.visited.len() {
            let t = self.visited[self.members_done];
            self.members_done += 1;
            let Some(id) = t.type_id() else { continue };
            let mut more: Vec<Ty> = match t {
                Ty::Class(c) => types.class_fields(c).iter().map(|(_, f)| f.ty).collect(),
                Ty::Record(_) => types.fields(t).iter().map(|f| f.ty).collect(),
                _ => Vec::new(),
            };
            for p in types.class_properties(id) {
                more.push(p.ty);
                more.extend(p.params.iter().copied());
            }
            for m in types.class_methods(id) {
                if let Some(r) = m.routine {
                    let r = &routines[r.0 as usize];
                    more.extend(r.params.iter().map(|p| p.ty));
                    more.extend(r.ret);
                }
            }
            for ty in more {
                self.ty(types, ty);
            }
        }
    }
}

/// The routines, the types of key equalities, and the types and classes the walked bodies refer
/// to.
#[derive(Default)]
struct Refs {
    routines: Vec<RoutineId>,
    values: Vec<Ty>,
    tys: Vec<Ty>,
    classes: Vec<TypeId>,
    /// The global variables the bodies read or write (their types are named too).
    globals: Vec<super::hir::GlobalId>,
    /// The built-ins of `System.Rtti` the walked bodies use (`docs/spec/rtti.md` 1.5, 1.5.1).
    wants: super::invoke::RttiWants,
}

impl HirVisit for Refs {
    fn ty(&mut self, t: &mut Ty) {
        if matches!(
            t,
            Ty::Class(_)
                | Ty::Weak(_)
                | Ty::ClassRef(_)
                | Ty::Record(_)
                | Ty::Intf(_)
                | Ty::Array(_)
                | Ty::DynArray(_)
                | Ty::OpenArray(_)
                | Ty::Proc(_)
                | Ty::Callable(_)
                | Ty::Distinct(_)
        ) {
            self.tys.push(*t);
        }
    }
    fn type_id(&mut self, id: &mut TypeId) {
        self.classes.push(*id);
    }
    fn global(&mut self, g: &mut super::hir::GlobalId) {
        self.globals.push(*g);
    }
    fn routine(&mut self, r: &mut RoutineId) {
        self.routines.push(*r);
    }
    fn expr(&mut self, e: &mut super::hir::Expr) {
        if let super::hir::ExprKind::Builtin { func, .. } = &e.kind {
            self.wants.note(*func);
        }
    }
    fn key(
        &mut self,
        _op: KeyOp,
        ty: Ty,
        _func: &mut Option<RoutineId>,
        _span: crate::source::TextRange,
    ) {
        self.values.push(ty);
    }
}
