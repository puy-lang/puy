//! The types built into the compiler in `puy doc` (`docs/spec/doc-comments.md` 4.6): no source
//! declares them, so their names stand for the helpers with their members.

use puy_core::doc::{Decl, Kind, Reader, Unit};
use puy_core::sema::builtins;
use puy_core::sema::types::{TYPE_NAMES, Ty};
use puy_core::source::SourceProvider;

use super::lifetime::Lifetimes;
use super::render::Shown;
use super::{Candidate, Found, find_in};

/// The helper of the types of dates, and its unit (`docs/spec/stdlib/System.SysUtils/DateTime.md`).
const DATE_HELPER: (&str, &str) = ("System.SysUtils", "TDateTimeHelper");

/// A type built into the compiler that has helpers.
struct BuiltInType {
    /// Its name, as declared
    name: &'static str,
    /// The type `name` is another name for
    alias_of: Option<&'static str>,
    /// Its helpers and their units: the members of the first hide those of the next
    /// (`docs/spec/objects.md` 10.4)
    helpers: Vec<(&'static str, &'static str)>,
}

/// The name a type is declared with first: the others are other names for it.
fn first_name(ty: Ty) -> &'static str {
    let (name, _) = TYPE_NAMES
        .iter()
        .find(|(_, t)| *t == ty)
        .expect("the built-in helpers are for types with names");
    name
}

/// The helper of `System` for a type.
fn system_helper(ty: Ty) -> Option<(&'static str, &'static str)> {
    let (name, ..) = builtins::built_in_helpers().find(|(_, target, _)| *target == ty)?;
    Some(("System", name))
}

/// The built-in type `name`, when it has helpers.
fn lookup(name: &str) -> Option<BuiltInType> {
    if let Some((name, ty)) = TYPE_NAMES
        .iter()
        .find(|(n, _)| n.eq_ignore_ascii_case(name))
    {
        return Some(BuiltInType {
            name,
            alias_of: Some(first_name(*ty)).filter(|first| first != name),
            helpers: vec![system_helper(*ty)?],
        });
    }
    // Types of their own made from `Double`, which keep its members
    let name = puy_stdlib::DATE_TYPE_NAMES
        .iter()
        .find(|n| n.eq_ignore_ascii_case(name))?;
    let mut helpers = vec![DATE_HELPER];
    helpers.extend(system_helper(Ty::Double));
    Some(BuiltInType {
        name,
        alias_of: None,
        helpers,
    })
}

/// Adds to `System` the members the compiler gives its helpers, which its source does not
/// declare, and the helpers that have no other.
pub fn add_members(system: &mut Unit) {
    let mut source = String::from("unit System;\ninterface\ntype\n");
    for (helper, target, member) in builtins::built_in_helpers() {
        let target = first_name(target);
        source.push_str(&format!(
            "{helper} = record helper for {target}\npublic\n{member}\nend;\n"
        ));
    }
    source.push_str("implementation\nend.\n");
    let mut provider = puy_core::source::MemorySourceProvider::default();
    let built_in = Reader::new(Vec::new())
        .read("<System>", source.into_bytes(), None, &mut provider)
        .expect("the declarations of the built-in members have no errors");
    // Where a helper that the source does not declare goes: after the one before it
    let mut next = 0;
    for helper in built_in.decls {
        match system
            .decls
            .iter()
            .position(|d| d.kind == Kind::Type && d.has_name(&helper.names[0]))
        {
            Some(i) => {
                system.decls[i].members.extend(helper.members);
                next = i + 1;
            }
            None => {
                system.decls.insert(next, helper);
                next += 1;
            }
        }
    }
}

/// What `puy doc` shows for the path of a built-in type (`Double`) or of a member of it
/// (`Double.ToBits`): empty when it is no such path.
pub fn find(
    path: &[String],
    reader: &mut Reader,
    provider: &mut dyn SourceProvider,
    lifetimes: &mut Lifetimes,
) -> Vec<Found> {
    let Some((name, member)) = path.split_first() else {
        return Vec::new();
    };
    let Some(ty) = lookup(name) else {
        return Vec::new();
    };
    let mut found = Vec::new();
    for (unit, helper) in &ty.helpers {
        let unit = puy_stdlib::find(unit).expect("the units of the helpers are in the library");
        let path: Vec<String> = [helper.to_string()].iter().chain(member).cloned().collect();
        let unit = Candidate::stdlib(unit);
        found.extend(find_in(&unit, &path, reader, provider, lifetimes));
        // A member of the first helper hides those of the next
        if !member.is_empty() && !found.is_empty() {
            break;
        }
    }
    if !found.is_empty() {
        found[0].intro = Some(match member {
            [] => type_intro(&ty, &found),
            _ => member_intro(&ty, &found[0]),
        });
    }
    found
}

/// `` `NativeInt` is another name for `Int64`, a type built into the compiler ``.
fn what_it_is(ty: &BuiltInType) -> String {
    match ty.alias_of {
        Some(first) => format!(
            "`{}` is another name for `{first}`, a type built into the compiler",
            ty.name
        ),
        None => format!("`{}` is a type built into the compiler", ty.name),
    }
}

/// The unit to add to `uses` for a helper.
fn uses_note(unit: &str) -> String {
    match unit {
        "System" => String::new(),
        _ => format!(" (with `{unit}` in `uses`)"),
    }
}

fn type_intro(ty: &BuiltInType, found: &[Found]) -> String {
    let helpers: Vec<String> = ty
        .helpers
        .iter()
        .map(|(unit, helper)| format!("`{unit}.{helper}`{}", uses_note(unit)))
        .collect();
    let members: Vec<&Decl> = declarations(&found[0])
        .flat_map(|d| &d.members)
        .filter(|m| !m.is_private())
        .collect();
    let example = |on_type: bool| {
        let m = members.iter().find(|m| is_on_type(m) == on_type)?;
        Some(written(ty, m))
    };
    let mut forms = Vec::new();
    if let Some(e) = example(false) {
        forms.push(format!("on a value `X` of the type (`{e}`)"));
    }
    if let Some(e) = example(true) {
        forms.push(format!("on the name of the type (`{e}`)"));
    }
    format!(
        "# {}\n\n{}. Its members are declared in the {} {}: write them {}.\n",
        ty.name,
        what_it_is(ty),
        if helpers.len() == 1 {
            "helper"
        } else {
            "helpers"
        },
        helpers.join(" and "),
        forms.join(" or ")
    )
}

fn member_intro(ty: &BuiltInType, found: &Found) -> String {
    let mut forms: Vec<String> = Vec::new();
    for d in declarations(found) {
        let form = format!("`{}`", written(ty, d));
        if !forms.contains(&form) {
            forms.push(form);
        }
    }
    let on_value = declarations(found).any(|d| !is_on_type(d));
    let first = declarations(found)
        .next()
        .expect("a member was found in the helper");
    format!(
        "# {}.{}\n\n{}. Write the member as {}{}{}.\n",
        ty.name,
        first.names[0],
        what_it_is(ty),
        forms.join(" or "),
        if on_value {
            ", for a value `X` of the type"
        } else {
            ""
        },
        uses_note(&found.shown.name)
    )
}

fn declarations(found: &Found) -> impl Iterator<Item = &Decl> {
    found.decls.iter().flatten().map(|(_, d)| d)
}

/// Whether a member is written on the name of the type, not on a value.
fn is_on_type(member: &Decl) -> bool {
    member.of_class || member.kind == Kind::Const
}

/// How a program writes a member of the type.
fn written(ty: &BuiltInType, member: &Decl) -> String {
    let receiver = if is_on_type(member) { ty.name } else { "X" };
    format!("{receiver}.{}", member.names[0])
}

/// The name the members of `d` are looked up with: for a helper of a built-in type, the type.
pub fn type_of_helper<'a>(shown: &Shown, d: &'a Decl) -> &'a str {
    let name = &d.names[0];
    let helper_for = d.type_info.as_ref().and_then(|i| i.helper_for.as_deref());
    helper_for
        .filter(|target| {
            lookup(target).is_some_and(|ty| {
                ty.helpers[0].0 == shown.name && ty.helpers[0].1.eq_ignore_ascii_case(name)
            })
        })
        .unwrap_or(name)
}

/// The note for a member that a built-in type does not have.
pub fn no_member(parts: &[String]) -> Option<String> {
    let path = match parts {
        [system, rest @ ..] if system.eq_ignore_ascii_case("System") => rest,
        _ => parts,
    };
    let [name, member] = path else {
        return None;
    };
    let ty = lookup(name)?;
    Some(format!(
        "  = note: `{}` is built into the compiler and has no member `{member}`; `puy doc {}` shows its members\n",
        ty.name, ty.name
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    // Every helper of the compiler is found through each name of its type, with the member the
    // compiler gives it.
    #[test]
    fn built_in_members_are_found_by_type() {
        let mut reader = Reader::new(Vec::new());
        let mut provider = puy_core::source::MemorySourceProvider::default();
        let mut lifetimes = Lifetimes::new(&[], Vec::new(), crate::runtime::extensions());
        for (name, ty) in TYPE_NAMES {
            let member = match ty {
                Ty::TypeInfo => continue,
                Ty::String | Ty::Utf8String => "Length",
                _ => "ToString",
            };
            let path = [name.to_string(), member.to_string()];
            let found = find(&path, &mut reader, &mut provider, &mut lifetimes);
            assert_eq!(found.len(), 1, "{name}");
        }
        assert!(reader.errors.is_empty());
    }
}
