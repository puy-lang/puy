//! Whether the instances of a class are freed on their own (`docs/spec/doc-comments.md` 4.5): its
//! ancestors are followed through the declarations of the units that declare them, as the
//! compiler resolves their names (`docs/spec/units.md` 3), without the semantic analysis.
//!
//! What cannot be followed (an ancestor in a unit that has errors or is not at hand) gives
//! `None`: nothing is said about the class.

use std::collections::HashMap;
use std::rc::Rc;

use puy_core::doc::{Decl, Kind, Lifetime, Reader, Unit};
use puy_core::driver::{PackageRoot, UnitPrefix};
use puy_core::ext::ExtensionSet;
use puy_core::sema::builtins::{self, SystemName};
use puy_core::sema::types::{TOBJECT, Ty};
use puy_core::source::SourceProvider;

use super::render::Origin;
use super::{Candidate, Source, units_of};

/// The names followed for one class before giving up, as wrong code can lead around in circles
/// (`TA = class(TA.TB)`).
const MAX_NAMES: u32 = 500;

/// A package whose units can declare ancestors.
pub struct Package {
    /// Its root, as in [`Source::File`].
    root: String,
    /// The prefix of the units other packages see (`docs/spec/packages.md` 3.2).
    prefix: Option<UnitPrefix>,
    /// The packages it uses the units of, among [`Lifetimes::packages`].
    dependencies: Vec<usize>,
    /// Its units, listed when first needed.
    units: Option<Vec<Candidate>>,
}

/// Finds how the classes of units are freed, keeping the units read for it.
pub struct Lifetimes {
    /// Apart from the one of the units shown: the errors in the units of ancestors are not
    /// reported.
    reader: Reader,
    packages: Vec<Package>,
    extensions: ExtensionSet,
    /// By where they are and their lowercase names; `None` for those that cannot be read.
    units: HashMap<(Home, String), Option<Rc<Loaded>>>,
    /// The names that can still be followed for the current class.
    left: u32,
}

/// Where a unit is, which decides the units it sees.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Home {
    /// An index of [`Lifetimes::packages`]
    Package(usize),
    /// The standard library, or an extension
    Library,
}

struct Loaded {
    home: Home,
    unit: Unit,
}

/// A type declared in a unit: the indices of the declarations that lead to it, the outermost
/// first.
#[derive(Clone)]
struct At {
    unit: Rc<Loaded>,
    path: Vec<usize>,
}

impl At {
    fn decl(&self) -> &Decl {
        let (first, rest) = self.path.split_first().expect("a type has a place");
        rest.iter()
            .fold(&self.unit.unit.decls[*first], |d, &i| &d.members[i])
    }

    fn member(&self, i: usize) -> At {
        let mut path = self.path.clone();
        path.push(i);
        At {
            unit: self.unit.clone(),
            path,
        }
    }

    /// The types it is nested in, the innermost first, with the index of the member of each that
    /// leads to it.
    fn enclosing(&self) -> impl Iterator<Item = (At, usize)> + '_ {
        (1..self.path.len()).rev().map(|n| {
            let outer = At {
                unit: self.unit.clone(),
                path: self.path[..n].to_vec(),
            };
            (outer, self.path[n])
        })
    }
}

/// What a name in the heading of a class leads to.
enum Target {
    Declared(At),
    /// A class built into the compiler
    Class(Lifetime),
    Interface,
}

/// From where a nested type is looked for.
#[derive(Clone, Copy)]
enum From {
    /// From the member of this index of the type: `innermost` when no type is between them
    Inside { member: usize, innermost: bool },
    /// By the name of the type before it (`TOuter.TInner`)
    Outside,
}

enum Lookup {
    Found(Target),
    /// Nothing visible has the name.
    Missing,
    /// Something that cannot be read may have it, or it is no class or interface.
    Unknown,
}

/// A name between the `.` of a type, with the number of its type arguments.
#[derive(Debug, PartialEq, Eq)]
struct Segment {
    name: String,
    arity: usize,
}

impl Lifetimes {
    /// For units that see the packages given.
    pub fn new(defines: &[String], packages: Vec<Package>, extensions: ExtensionSet) -> Lifetimes {
        Lifetimes {
            reader: Reader::new(defines.to_vec()),
            packages,
            extensions,
            units: HashMap::new(),
            left: 0,
        }
    }

    /// Sets [`Lifetime`] in the classes of the unit `name` read from `source`.
    pub fn annotate(
        &mut self,
        name: &str,
        source: &Source,
        unit: &mut Unit,
        provider: &mut dyn SourceProvider,
    ) {
        let home = match source {
            Source::Text(_) => Home::Library,
            Source::File { root, .. } => match self.packages.iter().position(|p| p.root == *root) {
                Some(p) => Home::Package(p),
                None => return,
            },
        };
        let loaded = Rc::new(Loaded {
            home,
            unit: unit.clone(),
        });
        self.units
            .insert((home, name.to_ascii_lowercase()), Some(loaded.clone()));
        for (i, d) in unit.decls.iter_mut().enumerate() {
            let at = At {
                unit: loaded.clone(),
                path: vec![i],
            };
            self.annotate_decl(d, &at, provider);
        }
    }

    fn annotate_decl(&mut self, d: &mut Decl, at: &At, provider: &mut dyn SourceProvider) {
        for (i, m) in d.members.iter_mut().enumerate() {
            self.annotate_decl(m, &at.member(i), provider);
        }
        if let Some(info) = &mut d.type_info
            && info.form == "class"
        {
            self.left = MAX_NAMES;
            info.lifetime = self.lifetime(at.clone(), provider);
        }
    }

    /// The lifetime of the class at `at`.
    fn lifetime(&mut self, mut at: At, provider: &mut dyn SourceProvider) -> Option<Lifetime> {
        loop {
            if at.decl().is_forward() {
                return None;
            }
            match self.parent(&at, provider)? {
                Target::Declared(next) => at = next,
                Target::Class(lifetime) => return Some(lifetime),
                // `class(IFoo)` has no parent written
                Target::Interface => return Some(Lifetime::Manual),
            }
        }
    }

    /// What the class at `at` inherits from, or what the alias there names.
    fn parent(&mut self, at: &At, provider: &mut dyn SourceProvider) -> Option<Target> {
        let info = at.decl().type_info.as_ref()?;
        let name = match info.form {
            "class" => match info.parents.first() {
                Some(name) => name,
                None => return Some(Target::Class(Lifetime::Manual)),
            },
            "interface" => return Some(Target::Interface),
            "alias" => info.definition.as_ref()?,
            _ => return None,
        };
        self.resolve(&segments(name)?, at, provider)
    }

    /// What the type name `name` in the heading of the type at `at` leads to.
    fn resolve(
        &mut self,
        name: &[Segment],
        at: &At,
        provider: &mut dyn SourceProvider,
    ) -> Option<Target> {
        self.left = self.left.checked_sub(1)?;
        let (first, rest) = name.split_first()?;
        let (mut target, rest) = match self.visible(first, at, provider) {
            Lookup::Found(target) => (target, rest),
            _ => self.qualified(name, at, provider)?,
        };
        for segment in rest {
            let Target::Declared(outer) = target else {
                return None;
            };
            target = match self.nested(segment, outer, &at.unit, From::Outside, provider) {
                Lookup::Found(target) => target,
                _ => return None,
            };
        }
        Some(target)
    }

    /// The type a name without a unit means (`docs/spec/units.md` 3.1): one of the types around
    /// `at`, of its unit, of the units it uses, then of `System`.
    fn visible(&mut self, name: &Segment, at: &At, provider: &mut dyn SourceProvider) -> Lookup {
        // The names of the compiler are taken for its own even when something that is not at
        // hand could hide them: hardly any does, and most classes would be unknown
        let or_built_in = || match built_in(name) {
            Lookup::Missing => Lookup::Unknown,
            found => found,
        };
        for (i, (outer, member)) in at.enclosing().enumerate() {
            let innermost = i == 0;
            match self.nested(
                name,
                outer,
                &at.unit,
                From::Inside { member, innermost },
                provider,
            ) {
                Lookup::Missing => {}
                Lookup::Unknown => return or_built_in(),
                found => return found,
            }
        }
        let own = &at.unit.unit.decls;
        if let Some(i) = position(own, name, |_| true) {
            // One declared later is only seen from its own section, which is not known here
            if i >= at.path[0] {
                return or_built_in();
            }
            return Lookup::Found(Target::Declared(At {
                unit: at.unit.clone(),
                path: vec![i],
            }));
        }
        let mut unread = false;
        for used in at.unit.unit.uses.iter().filter(|u| u.alias.is_none()) {
            match self.unit(at.unit.home, &used.name, provider) {
                Some(unit) => {
                    if let Some(found) = declared_in(&unit, name) {
                        return Lookup::Found(found);
                    }
                }
                None => unread = true,
            }
        }
        match built_in(name) {
            Lookup::Missing if unread => Lookup::Unknown,
            Lookup::Missing => self.in_system(name, provider),
            found => found,
        }
    }

    /// The type nested in the one at `outer` or in its ancestors, for a name written in `unit`. Unknown when it depends on
    /// more than the visibility and the unit whether it is seen (`docs/spec/objects.md` 2.5).
    fn nested(
        &mut self,
        name: &Segment,
        outer: At,
        unit: &Rc<Loaded>,
        from: From,
        provider: &mut dyn SourceProvider,
    ) -> Lookup {
        let innermost = matches!(
            from,
            From::Inside {
                innermost: true,
                ..
            }
        );
        // The member of `outer` itself it is looked for from
        let mut member = match from {
            From::Inside { member, .. } => Some(member),
            From::Outside => None,
        };
        let mut at = outer;
        let mut own = true;
        loop {
            let same_unit = Rc::ptr_eq(unit, &at.unit);
            // `None` when it is not known
            let seen = |d: &Decl| match d.visibility {
                Some("strict private") if innermost => Some(own),
                Some("private") => Some(same_unit),
                Some("strict private" | "strict protected") if !innermost => None,
                Some("protected") if !innermost && !same_unit => None,
                _ => Some(true),
            };
            let decl = at.decl();
            if let Some(i) = position(&decl.members, name, |d| seen(d) != Some(false)) {
                // One declared later is only seen from its own section, which is not known here
                let later = member.is_some_and(|m| i >= m);
                if later || seen(&decl.members[i]).is_none() {
                    return Lookup::Unknown;
                }
                return Lookup::Found(Target::Declared(at.member(i)));
            }
            let form = decl.type_info.as_ref().map_or("", |i| i.form);
            if !matches!(form, "class" | "alias") {
                return Lookup::Missing;
            }
            match self.parent(&at, provider) {
                Some(Target::Declared(next)) => at = next,
                Some(_) => return Lookup::Missing,
                None => return Lookup::Unknown,
            }
            own = false;
            member = None;
        }
    }

    /// The type a name after its unit (`System.Classes.TStream`) or the alias of one means, and
    /// the names after it.
    fn qualified<'n>(
        &mut self,
        name: &'n [Segment],
        at: &At,
        provider: &mut dyn SourceProvider,
    ) -> Option<(Target, &'n [Segment])> {
        for n in (1..name.len()).rev() {
            let (qualifier, rest) = name.split_at(n);
            if qualifier.iter().any(|s| s.arity > 0) {
                continue;
            }
            let qualifier: Vec<&str> = qualifier.iter().map(|s| s.name.as_str()).collect();
            let qualifier = qualifier.join(".");
            let (ty, rest) = rest
                .split_first()
                .expect("the qualifier is not the whole name");
            if qualifier.eq_ignore_ascii_case("System") {
                let found = match built_in(ty) {
                    Lookup::Missing => self.in_system(ty, provider),
                    found => found,
                };
                return match found {
                    Lookup::Found(target) => Some((target, rest)),
                    _ => None,
                };
            }
            let unit = if qualifier.eq_ignore_ascii_case(&at.unit.unit.name) {
                Some(at.unit.clone())
            } else {
                let mut uses = at.unit.unit.uses.iter();
                let used = uses.find(|u| {
                    let name = u.alias.as_ref().unwrap_or(&u.name);
                    name.eq_ignore_ascii_case(&qualifier)
                });
                match used {
                    Some(used) => Some(self.unit(at.unit.home, &used.name, provider)?),
                    None => None,
                }
            };
            if let Some(unit) = unit {
                // `System.SysUtils.Exception` is built into the compiler
                let target = declared_in(&unit, ty).or_else(|| match built_in(ty) {
                    Lookup::Found(target) if unit.is_sysutils() => Some(target),
                    _ => None,
                })?;
                return Some((target, rest));
            }
        }
        None
    }

    /// A type of the part of `System` written in Pascal.
    fn in_system(&mut self, name: &Segment, provider: &mut dyn SourceProvider) -> Lookup {
        match self.unit(Home::Library, "System", provider) {
            Some(unit) => declared_in(&unit, name).map_or(Lookup::Missing, Lookup::Found),
            None => Lookup::Unknown,
        }
    }

    /// The unit `name` as one of `home` sees it: of its package, of the packages it depends on,
    /// of the standard library, then of an extension.
    fn unit(
        &mut self,
        home: Home,
        name: &str,
        provider: &mut dyn SourceProvider,
    ) -> Option<Rc<Loaded>> {
        if let Home::Package(p) = home {
            if self.has_unit(p, name, provider) {
                return self.load(Home::Package(p), name, provider);
            }
            for d in self.packages[p].dependencies.clone() {
                let prefix = self.packages[d].prefix.as_ref();
                if prefix.is_some_and(|x| x.covers(name)) && self.has_unit(d, name, provider) {
                    return self.load(Home::Package(d), name, provider);
                }
            }
        }
        self.load(Home::Library, name, provider)
    }

    fn has_unit(&mut self, p: usize, name: &str, provider: &mut dyn SourceProvider) -> bool {
        self.units_named(p, name, provider).next().is_some()
    }

    /// The units `name` of the package `p`: more than one is an error of the compiler (E2506).
    fn units_named<'a>(
        &'a mut self,
        p: usize,
        name: &'a str,
        provider: &mut dyn SourceProvider,
    ) -> impl Iterator<Item = &'a Candidate> {
        let package = &mut self.packages[p];
        let reader = &mut self.reader;
        package
            .units
            .get_or_insert_with(|| {
                units_of(
                    &package.root,
                    &Origin::Package(None),
                    None,
                    reader,
                    provider,
                )
            })
            .iter()
            .filter(move |c| c.name.eq_ignore_ascii_case(name))
    }

    /// The unit `name` that is in `home`.
    fn load(
        &mut self,
        home: Home,
        name: &str,
        provider: &mut dyn SourceProvider,
    ) -> Option<Rc<Loaded>> {
        let key = (home, name.to_ascii_lowercase());
        if let Some(loaded) = self.units.get(&key) {
            return loaded.clone();
        }
        let candidate = match home {
            Home::Package(p) => {
                let mut named = self.units_named(p, name, provider);
                let first = named.next().cloned();
                first.filter(|_| named.next().is_none())
            }
            Home::Library => match puy_stdlib::find(name) {
                Some(unit) => Some(Candidate::stdlib(unit)),
                None => self.extensions.find(name).map(|e| Candidate {
                    name: e.unit.to_string(),
                    origin: Origin::Extension,
                    source: Source::Text(e.source.into()),
                }),
            },
        };
        let loaded = candidate
            .and_then(|c| c.read(&mut self.reader, provider))
            .map(|shown| {
                Rc::new(Loaded {
                    home,
                    unit: shown.unit,
                })
            });
        self.units.insert(key, loaded.clone());
        loaded
    }
}

impl Loaded {
    fn is_sysutils(&self) -> bool {
        self.home == Home::Library && self.unit.name.eq_ignore_ascii_case("System.SysUtils")
    }
}

impl Package {
    /// The packages a file of the package `root` sees: itself, then those it depends on,
    /// directly or not.
    pub fn with_dependencies(root: &str, package: &PackageRoot) -> Vec<Package> {
        // They come after the package itself
        let after = |list: &[usize]| list.iter().map(|i| i + 1).collect();
        let own = Package {
            root: root.to_string(),
            prefix: package.unit_prefix.clone(),
            dependencies: after(&package.dependencies),
            units: None,
        };
        let others = package.packages.iter().map(|d| Package {
            root: d.root.clone(),
            prefix: Some(d.prefix.clone()),
            dependencies: after(&d.dependencies),
            units: None,
        });
        std::iter::once(own).chain(others).collect()
    }

    /// The members of a workspace (their roots and prefixes), taken to see each other.
    pub fn members(members: Vec<(String, Option<UnitPrefix>)>) -> Vec<Package> {
        let count = members.len();
        let package = |(i, (root, prefix))| Package {
            root,
            prefix,
            dependencies: (0..count).filter(|d| *d != i).collect(),
            units: None,
        };
        members.into_iter().enumerate().map(package).collect()
    }
}

/// The type `name` among the declarations of the unit.
fn declared_in(unit: &Rc<Loaded>, name: &Segment) -> Option<Target> {
    let i = position(&unit.unit.decls, name, |_| true)?;
    Some(Target::Declared(At {
        unit: unit.clone(),
        path: vec![i],
    }))
}

fn position(decls: &[Decl], name: &Segment, seen: impl Fn(&Decl) -> bool) -> Option<usize> {
    decls.iter().position(|d| {
        let arity = d.type_info.as_ref().map_or(0, |i| i.params.len());
        d.kind == Kind::Type && d.has_name(&name.name) && arity == name.arity && seen(d)
    })
}

/// A class or an interface of `System` that the compiler declares itself.
fn built_in(name: &Segment) -> Lookup {
    if name.arity > 0 {
        return Lookup::Missing;
    }
    match builtins::lookup_system(&name.name.to_ascii_lowercase()) {
        Some(SystemName::Type(Ty::Class(c))) => Lookup::Found(Target::Class(match c {
            TOBJECT => Lifetime::Manual,
            // `TRefObject` and its descendants (`docs/spec/objects.md` 14.1)
            _ => Lifetime::ReferenceCounted,
        })),
        Some(SystemName::Type(Ty::Intf(_))) => Lookup::Found(Target::Interface),
        _ => Lookup::Missing,
    }
}

/// The names between the `.` of a type as [`Decl`] shows it (`TOuter<Integer>.TInner`). `None`
/// for what is not a name (`array of Integer`).
fn segments(text: &str) -> Option<Vec<Segment>> {
    let mut out = Vec::new();
    let mut depth = 0usize;
    let mut name = String::new();
    let mut arity = 0;
    for c in text.chars().chain(['.']) {
        match c {
            '<' => {
                depth += 1;
                arity += usize::from(depth == 1);
            }
            '>' => depth = depth.checked_sub(1)?,
            ',' if depth == 1 => arity += 1,
            '.' if depth == 0 => {
                let plain = puy_core::syntax::ident_name(name.trim()).to_string();
                if plain.is_empty() || !plain.chars().all(|c| c == '_' || c.is_alphanumeric()) {
                    return None;
                }
                out.push(Segment { name: plain, arity });
                name.clear();
                arity = 0;
            }
            c if depth == 0 => name.push(c),
            _ => {}
        }
    }
    (depth == 0).then_some(out)
}

#[cfg(test)]
mod tests {
    use super::segments;

    // The type arguments are counted at the outermost level only; what is not a name is refused.
    #[test]
    fn type_names_are_split() {
        let split = |text| {
            let names = segments(text)?;
            let names = names.iter().map(|s| format!("{}/{}", s.name, s.arity));
            Some(names.collect::<Vec<_>>().join(" "))
        };
        for (text, names) in [
            ("TObject", "TObject/0"),
            ("System.Classes.&TStream", "System/0 Classes/0 TStream/0"),
            ("TEnumerable<TPair<K, V>>", "TEnumerable/1"),
            ("TOuter<Integer>.TMap<A.B, C>", "TOuter/1 TMap/2"),
        ] {
            assert_eq!(split(text).as_deref(), Some(names), "{text}");
        }
        for text in ["array of Integer", "string[10]", "TList<T", "TList>", ""] {
            assert_eq!(split(text), None, "{text}");
        }
    }
}
