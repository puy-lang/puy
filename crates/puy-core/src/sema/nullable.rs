//! The type arguments of `Nullable<T>` of `System` (`docs/spec/stdlib/System/Nullable.md`): a
//! reference type, whose values already have `nil` for no value, is E0799. Checked once the
//! instantiations are made, so that a type parameter written in a generic definition is checked
//! where the definition is instantiated (as E0794; `docs/spec/isolates.md` 1.3).

use super::transferable::Program;
use super::types::{Ty, TypeKind, TypeTable};
use crate::diagnostics::{Code, Diagnostic, Stage};
use crate::source::Span;

/// The full name of the generic definition, without its type parameters.
const NULLABLE: &str = "System.Nullable";

/// The label of the place in a generic definition where `Nullable<T>` is written with a type
/// parameter.
const WRITTEN_HERE: &str = "`Nullable<T>` written here";

/// Whether the values of `ty` are references that can be `nil`: classes, class references,
/// interfaces, procedural types, method pointers and anonymous methods.
fn is_reference(types: &TypeTable, ty: Ty) -> bool {
    matches!(
        types.root(ty),
        Ty::Class(_) | Ty::ClassRef(_) | Ty::Intf(_) | Ty::Weak(_) | Ty::Proc(_) | Ty::Callable(_)
    )
}

/// E0799 for each instantiation of `Nullable<T>` whose type argument is a reference type.
pub(super) fn check_program(p: &Program<'_>, diags: &mut Vec<Diagnostic>) {
    for inst in &p.types.instances {
        let full = p
            .types
            .get(inst.def)
            .full_name
            .as_deref()
            .unwrap_or_default();
        if full.split('<').next() != Some(NULLABLE) {
            continue;
        }
        let [arg] = inst.args[..] else { continue };
        if p.types.has_param(arg) || !is_reference(p.types, arg) {
            continue;
        }
        // Without a place in the user's code, the outermost place in a definition, else the
        // declaration of `Nullable<T>` (as E0794), so that no instantiation passes unreported
        let (origin, mut inner) = p.type_site(inst.id);
        let origin = match origin {
            Some(o) => o,
            None if !inner.is_empty() => inner.remove(0),
            None => {
                let d = p.types.get(inst.def);
                let TypeKind::Record {
                    unit: Some(unit), ..
                } = d.kind
                else {
                    continue;
                };
                let Some(&file) = p.unit_files.get(unit as usize) else {
                    continue;
                };
                Span::new(file, d.span)
            }
        };
        let mut d = Diagnostic::error(
            Code::E(799),
            format!(
                "type argument `{}` of `Nullable<T>` cannot be a reference type; use `nil` for no value",
                p.types.name(arg)
            ),
            Stage::Sema,
        )
        .with_primary(origin, "");
        for s in inner {
            d = d.with_secondary(s, WRITTEN_HERE);
        }
        diags.push(d);
    }
}
