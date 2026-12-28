//! Dependency resolution with PubGrub (`docs/spec/packages.md` 5, `docs/design/packages.md` 5).
//!
//! Written from the published description of the algorithm (the solver document of Dart's
//! `pub`): unit propagation, decisions, and conflict resolution that learns the incompatibilities
//! it derives. When no solution exists, the derivation of the failure is explained in English
//! text and as JSON.

use crate::semver::{Bound, Version, VersionSet};
use puy_core::diagnostics::json::json_string;
use std::collections::{BTreeMap, BTreeSet};

/// A version of a package as a source lists it.
#[derive(Clone, Debug)]
pub struct Candidate {
    pub version: Version,
    pub yanked: bool,
}

/// What one version of a package needs.
#[derive(Clone, Debug, Default)]
pub struct PackageVersion {
    /// The dependencies: package names and ranges
    pub dependencies: Vec<(String, VersionSet)>,
    /// The lowest puy the version works with (`toolchain` of its `puy.toml`)
    pub toolchain: Option<Version>,
}

/// Where the resolver learns about packages: their versions and what each version needs.
pub trait DependencyProvider {
    type Error;
    /// The versions of `package`, in any order (none for a package that does not exist).
    fn versions(&mut self, package: &str) -> Result<Vec<Candidate>, Self::Error>;
    /// The dependencies and the `toolchain` of a version that [`Self::versions`] listed.
    fn dependencies(
        &mut self,
        package: &str,
        version: &Version,
    ) -> Result<PackageVersion, Self::Error>;
}

/// The package being resolved.
pub struct Root {
    pub name: String,
    pub version: Version,
    pub dependencies: Vec<(String, VersionSet)>,
}

/// Which packages ignore the lock file.
#[derive(Clone, Debug, Default)]
pub enum Upgrade {
    #[default]
    None,
    All,
    Only(BTreeSet<String>),
}

impl Upgrade {
    /// Whether `name` ignores the lock file.
    pub fn includes(&self, name: &str) -> bool {
        match self {
            Upgrade::None => false,
            Upgrade::All => true,
            Upgrade::Only(names) => names.contains(name),
        }
    }
}

#[derive(Clone)]
pub struct Options {
    /// The versions of the lock file: tried first when they are in range
    pub locked: BTreeMap<String, Version>,
    pub upgrade: Upgrade,
    /// The version of this puy: versions whose `toolchain` is newer are not chosen
    pub toolchain: Version,
}

#[derive(Debug)]
pub enum ResolveError<E> {
    /// No set of versions satisfies the dependencies
    NoSolution(NoSolution),
    /// The provider failed
    Provider(E),
}

/// Resolves the dependencies of `root`: one version for each package it needs, directly or not
/// (the root itself is not in the result).
pub fn resolve<P: DependencyProvider>(
    provider: &mut P,
    root: &Root,
    options: &Options,
) -> Result<BTreeMap<String, Version>, ResolveError<P::Error>> {
    let mut solver = Solver {
        provider,
        root,
        options,
        incompats: Vec::new(),
        by_package: BTreeMap::new(),
        solution: Solution::default(),
        versions: BTreeMap::new(),
        infos: BTreeMap::new(),
    };
    solver.solve()?;
    let mut out = solver.solution.decisions;
    out.remove(&root.name);
    Ok(out)
}

/// A statement about the version of a package: it is in `set` (positive), or it is not (negative;
/// which also holds when the package is not chosen at all).
#[derive(Clone, Debug, PartialEq, Eq)]
struct Term {
    package: String,
    set: VersionSet,
    positive: bool,
}

impl Term {
    fn new(package: &str, set: VersionSet, positive: bool) -> Term {
        Term {
            package: package.to_string(),
            set,
            positive,
        }
    }

    fn negate(&self) -> Term {
        Term {
            positive: !self.positive,
            ..self.clone()
        }
    }

    /// Both terms at once (of the same package).
    fn intersect(&self, other: &Term) -> Term {
        let (set, positive) = match (self.positive, other.positive) {
            (true, true) => (self.set.intersection(&other.set), true),
            (true, false) => (self.set.difference(&other.set), true),
            (false, true) => (other.set.difference(&self.set), true),
            (false, false) => (self.set.union(&other.set), false),
        };
        Term {
            package: self.package.clone(),
            set,
            positive,
        }
    }

    /// `self` without `other`; `None` when nothing is left.
    fn difference(&self, other: &Term) -> Option<Term> {
        let t = self.intersect(&other.negate());
        (!(t.positive && t.set.is_empty())).then_some(t)
    }

    /// Whether `self` implies `other`.
    fn satisfies(&self, other: &Term) -> bool {
        match (self.positive, other.positive) {
            (true, true) => self.set.is_subset(&other.set),
            (true, false) => self.set.is_disjoint(&other.set),
            (false, true) => false,
            (false, false) => other.set.is_subset(&self.set),
        }
    }

    /// Whether `self` and `other` cannot both hold.
    fn contradicts(&self, other: &Term) -> bool {
        match (self.positive, other.positive) {
            (true, true) => self.set.is_disjoint(&other.set),
            (true, false) => self.set.is_subset(&other.set),
            (false, true) => other.set.is_subset(&self.set),
            (false, false) => false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Cause {
    /// The root package is chosen
    Root,
    /// A range of versions of a package depends on another package
    Dependency,
    /// No version of the package is in the range
    NoVersions,
    /// The versions need a newer puy
    Toolchain(Version),
    /// Derived from two incompatibilities
    Conflict(usize, usize),
}

/// A set of terms that cannot all hold.
#[derive(Clone, Debug)]
struct Incompat {
    terms: Vec<Term>,
    cause: Cause,
}

impl Incompat {
    fn new(terms: Vec<Term>, cause: Cause, root: &str) -> Incompat {
        // One term for each package: terms of the same package hold together
        let mut merged: Vec<Term> = Vec::new();
        for t in terms {
            match merged.iter_mut().find(|m| m.package == t.package) {
                Some(m) => *m = m.intersect(&t),
                None => merged.push(t),
            }
        }
        // The root is always chosen, so a derived statement need not say it
        if matches!(cause, Cause::Conflict(..)) && merged.len() > 1 {
            merged.retain(|t| !(t.positive && t.package == root));
        }
        Incompat {
            terms: merged,
            cause,
        }
    }

    fn is_failure(&self, root: &str) -> bool {
        match self.terms.as_slice() {
            [] => true,
            [t] => t.positive && t.package == root,
            _ => false,
        }
    }
}

struct Assignment {
    term: Term,
    level: usize,
    /// The incompatibility it was derived from; `None` for a decision
    cause: Option<usize>,
}

/// The partial solution: decisions and derivations, in order.
#[derive(Default)]
struct Solution {
    assignments: Vec<Assignment>,
    decisions: BTreeMap<String, Version>,
    /// All the assignments of each package together
    terms: BTreeMap<String, Term>,
}

#[derive(PartialEq, Eq)]
enum Relation {
    Satisfied,
    Contradicted,
    Inconclusive,
    /// All terms hold but the one at this index, which may
    AlmostSatisfied(usize),
}

impl Solution {
    fn level(&self) -> usize {
        self.decisions.len()
    }

    fn push(&mut self, term: Term, level: usize, cause: Option<usize>) {
        let all = match self.terms.get(&term.package) {
            Some(t) => t.intersect(&term),
            None => term.clone(),
        };
        self.terms.insert(term.package.clone(), all);
        self.assignments.push(Assignment { term, level, cause });
    }

    fn decide(&mut self, package: &str, version: &Version) {
        self.decisions.insert(package.to_string(), version.clone());
        let level = self.level();
        self.push(
            Term::new(package, VersionSet::exact(version), true),
            level,
            None,
        );
    }

    fn derive(&mut self, term: Term, cause: usize) {
        let level = self.level();
        self.push(term, level, Some(cause));
    }

    fn backtrack(&mut self, level: usize) {
        let keep = self
            .assignments
            .iter()
            .take_while(|a| a.level <= level)
            .count();
        let kept: Vec<Assignment> = self.assignments.drain(..).take(keep).collect();
        self.decisions.clear();
        self.terms.clear();
        for a in kept {
            if a.cause.is_none() {
                let v = a
                    .term
                    .set
                    .single_version()
                    .expect("a decision is one version")
                    .clone();
                self.decisions.insert(a.term.package.clone(), v);
            }
            self.push(a.term, a.level, a.cause);
        }
    }

    /// Whether the partial solution implies `term`.
    fn satisfies(&self, term: &Term) -> bool {
        self.terms
            .get(&term.package)
            .is_some_and(|t| t.satisfies(term))
    }

    fn relation(&self, incompat: &Incompat) -> Relation {
        let mut unsatisfied = None;
        for (i, t) in incompat.terms.iter().enumerate() {
            match self.terms.get(&t.package) {
                Some(all) if all.satisfies(t) => {}
                Some(all) if all.contradicts(t) => return Relation::Contradicted,
                _ if unsatisfied.is_some() => return Relation::Inconclusive,
                _ => unsatisfied = Some(i),
            }
        }
        match unsatisfied {
            None => Relation::Satisfied,
            Some(i) => Relation::AlmostSatisfied(i),
        }
    }

    /// The index of the first assignment after which the partial solution implies `term`.
    fn satisfier(&self, term: &Term) -> usize {
        let mut all: Option<Term> = None;
        for (i, a) in self.assignments.iter().enumerate() {
            if a.term.package != term.package {
                continue;
            }
            let next = match &all {
                Some(t) => t.intersect(&a.term),
                None => a.term.clone(),
            };
            if next.satisfies(term) {
                return i;
            }
            all = Some(next);
        }
        unreachable!("the partial solution implies the term")
    }
}

struct Solver<'a, P: DependencyProvider> {
    provider: &'a mut P,
    root: &'a Root,
    options: &'a Options,
    /// Every incompatibility, those derived while resolving a conflict included
    incompats: Vec<Incompat>,
    /// The incompatibilities in use, by the packages of their terms
    by_package: BTreeMap<String, Vec<usize>>,
    solution: Solution,
    /// The versions of each package, oldest first
    versions: BTreeMap<String, Vec<Candidate>>,
    infos: BTreeMap<(String, Version), PackageVersion>,
}

type Step<T, E> = Result<T, ResolveError<E>>;

impl<P: DependencyProvider> Solver<'_, P> {
    fn solve(&mut self) -> Step<(), P::Error> {
        let root = self.root.name.clone();
        let root_term = Term::new(&root, VersionSet::exact(&self.root.version), false);
        self.add(Incompat::new(vec![root_term], Cause::Root, &root));
        let mut next = root;
        loop {
            self.propagate(next)?;
            match self.decide()? {
                Some(p) => next = p,
                None => return Ok(()),
            }
        }
    }

    fn push(&mut self, incompat: Incompat) -> usize {
        self.incompats.push(incompat);
        self.incompats.len() - 1
    }

    fn register(&mut self, id: usize) {
        for t in &self.incompats[id].terms {
            self.by_package
                .entry(t.package.clone())
                .or_default()
                .push(id);
        }
    }

    fn add(&mut self, incompat: Incompat) -> usize {
        let id = self.push(incompat);
        self.register(id);
        id
    }

    fn no_solution(&self, failure: usize) -> ResolveError<P::Error> {
        ResolveError::NoSolution(NoSolution {
            incompats: self.incompats.clone(),
            failure,
            root: self.root.name.clone(),
        })
    }

    fn propagate(&mut self, package: String) -> Step<(), P::Error> {
        let mut changed = vec![package];
        while let Some(package) = changed.pop() {
            let ids = self.by_package.get(&package).cloned().unwrap_or_default();
            for &id in ids.iter().rev() {
                match self.solution.relation(&self.incompats[id]) {
                    Relation::Satisfied => {
                        let learned = self.resolve_conflict(id)?;
                        let Relation::AlmostSatisfied(i) =
                            self.solution.relation(&self.incompats[learned])
                        else {
                            unreachable!("a learned incompatibility is almost satisfied")
                        };
                        let term = self.incompats[learned].terms[i].negate();
                        changed.clear();
                        changed.push(term.package.clone());
                        self.solution.derive(term, learned);
                        break;
                    }
                    Relation::AlmostSatisfied(i) => {
                        let term = self.incompats[id].terms[i].negate();
                        if !changed.contains(&term.package) {
                            changed.push(term.package.clone());
                        }
                        self.solution.derive(term, id);
                    }
                    Relation::Contradicted | Relation::Inconclusive => {}
                }
            }
        }
        Ok(())
    }

    /// Backjumps to where `id`, or an incompatibility derived from it, is almost satisfied, and
    /// returns that incompatibility.
    fn resolve_conflict(&mut self, id: usize) -> Step<usize, P::Error> {
        let mut current = id;
        loop {
            if self.incompats[current].is_failure(&self.root.name) {
                return Err(self.no_solution(current));
            }
            let incompat = &self.incompats[current];
            // The latest assignment that makes the incompatibility satisfied, and its term
            let found: Vec<usize> = incompat
                .terms
                .iter()
                .map(|t| self.solution.satisfier(t))
                .collect();
            let (k, &satisfier) = found
                .iter()
                .enumerate()
                .max_by_key(|&(_, &i)| i)
                .expect("a satisfied incompatibility that is not a failure has terms");
            let mut previous_level = found
                .iter()
                .enumerate()
                .filter(|&(i, _)| i != k)
                .map(|(_, &a)| self.solution.assignments[a].level)
                .fold(1, usize::max);
            let assignment = &self.solution.assignments[satisfier];
            let term = &incompat.terms[k];
            let difference = assignment.term.difference(term);
            if let Some(d) = &difference {
                let a = self.solution.satisfier(&d.negate());
                previous_level = previous_level.max(self.solution.assignments[a].level);
            }
            let cause = match assignment.cause {
                Some(cause) if previous_level == assignment.level => cause,
                _ => {
                    if current != id {
                        self.register(current);
                    }
                    self.solution.backtrack(previous_level);
                    return Ok(current);
                }
            };
            // Replace the satisfier by the incompatibility it was derived from
            let mut terms: Vec<Term> = incompat
                .terms
                .iter()
                .enumerate()
                .filter(|&(i, _)| i != k)
                .map(|(_, t)| t.clone())
                .collect();
            terms.extend(
                self.incompats[cause]
                    .terms
                    .iter()
                    .filter(|t| t.package != assignment.term.package)
                    .cloned(),
            );
            if let Some(d) = difference {
                terms.push(d.negate());
            }
            let derived = Incompat::new(terms, Cause::Conflict(current, cause), &self.root.name);
            current = self.push(derived);
        }
    }

    fn versions(&mut self, package: &str) -> Step<Vec<Candidate>, P::Error> {
        if let Some(v) = self.versions.get(package) {
            return Ok(v.clone());
        }
        let mut list = if package == self.root.name {
            vec![Candidate {
                version: self.root.version.clone(),
                yanked: false,
            }]
        } else {
            self.provider
                .versions(package)
                .map_err(ResolveError::Provider)?
        };
        list.sort_by(|a, b| a.version.cmp(&b.version));
        list.dedup_by(|a, b| a.version == b.version);
        self.versions.insert(package.to_string(), list.clone());
        Ok(list)
    }

    fn info(&mut self, package: &str, version: &Version) -> Step<PackageVersion, P::Error> {
        let key = (package.to_string(), version.clone());
        if let Some(i) = self.infos.get(&key) {
            return Ok(i.clone());
        }
        let info = if package == self.root.name {
            PackageVersion {
                dependencies: self.root.dependencies.clone(),
                toolchain: None,
            }
        } else {
            self.provider
                .dependencies(package, version)
                .map_err(ResolveError::Provider)?
        };
        self.infos.insert(key, info.clone());
        Ok(info)
    }

    /// The version of the lock file for `package`, unless it is being upgraded.
    fn locked(&self, package: &str) -> Option<&Version> {
        if self.options.upgrade.includes(package) {
            None
        } else {
            self.options.locked.get(package)
        }
    }

    /// Whether a version may be chosen: a yanked one only when the lock file has it.
    fn eligible(&self, package: &str, c: &Candidate) -> bool {
        !c.yanked || self.locked(package) == Some(&c.version)
    }

    fn too_new(&self, info: &PackageVersion) -> Option<Version> {
        info.toolchain
            .clone()
            .filter(|t| *t > self.options.toolchain)
    }

    /// Chooses a version for a package the partial solution needs but has not decided; returns
    /// the package, or `None` when every package is decided.
    fn decide(&mut self) -> Step<Option<String>, P::Error> {
        let pending: Vec<(String, VersionSet)> = self
            .solution
            .terms
            .values()
            .filter(|t| t.positive && !self.solution.decisions.contains_key(&t.package))
            .map(|t| (t.package.clone(), t.set.clone()))
            .collect();
        // The package with the fewest versions to choose from first
        let mut best: Option<(usize, String, VersionSet, Vec<Version>)> = None;
        for (package, set) in pending {
            let list = self.versions(&package)?;
            let choices: Vec<Version> = list
                .iter()
                .filter(|c| set.contains(&c.version) && self.eligible(&package, c))
                .map(|c| c.version.clone())
                .collect();
            if best.as_ref().is_none_or(|b| choices.len() < b.0) {
                best = Some((choices.len(), package, set, choices));
            }
        }
        let Some((_, package, set, choices)) = best else {
            return Ok(None);
        };
        let locked = self.locked(&package).cloned();
        let chosen = match locked.filter(|l| choices.contains(l)) {
            Some(l) => l,
            None => match choices.last() {
                Some(v) => v.clone(),
                None => {
                    let term = Term::new(&package, set, true);
                    self.add(Incompat::new(
                        vec![term],
                        Cause::NoVersions,
                        &self.root.name,
                    ));
                    return Ok(Some(package));
                }
            },
        };
        let info = self.info(&package, &chosen)?;
        if let Some(required) = self.too_new(&info) {
            let range = self.same_run(&package, &chosen, |s, info| {
                s.too_new(info).as_ref() == Some(&required)
            })?;
            let term = Term::new(&package, range, true);
            self.add(Incompat::new(
                vec![term],
                Cause::Toolchain(required),
                &self.root.name,
            ));
            return Ok(Some(package));
        }
        let mut conflict = false;
        for (dep, range) in &info.dependencies {
            let own = if package == self.root.name {
                VersionSet::exact(&chosen)
            } else {
                self.same_run(&package, &chosen, |s, info| {
                    s.too_new(info).is_none()
                        && info
                            .dependencies
                            .iter()
                            .find(|(d, _)| d == dep)
                            .map(|(_, r)| r)
                            == Some(range)
                })?
            };
            let terms = vec![
                Term::new(&package, own, true),
                Term::new(dep, range.clone(), false),
            ];
            let id = self.add(Incompat::new(terms, Cause::Dependency, &self.root.name));
            // Choosing the version would make it satisfied: unit propagation finds another
            conflict |= self.incompats[id]
                .terms
                .iter()
                .all(|t| t.package == package || self.solution.satisfies(t));
        }
        if !conflict {
            self.solution.decide(&package, &chosen);
        }
        Ok(Some(package))
    }

    /// The versions around `version` (itself included) that may be chosen and for which `same`
    /// holds, as a range that reaches to the next version for which it does not (or without an
    /// end when there is none): `@acme/a >=1.2.0` rather than `@acme/a 1.2.0`.
    fn same_run(
        &mut self,
        package: &str,
        version: &Version,
        same: impl Fn(&Self, &PackageVersion) -> bool,
    ) -> Step<VersionSet, P::Error> {
        let list = self.versions(package)?;
        let at = list
            .iter()
            .position(|c| c.version == *version)
            .expect("a listed version");
        let matches = |s: &mut Self, i: usize| -> Step<bool, P::Error> {
            let c = &list[i];
            if !s.eligible(package, c) {
                return Ok(false);
            }
            let info = s.info(package, &c.version)?;
            Ok(same(s, &info))
        };
        let mut low = at;
        while low > 0 && matches(self, low - 1)? {
            low -= 1;
        }
        let mut high = at;
        while high + 1 < list.len() && matches(self, high + 1)? {
            high += 1;
        }
        let lower = if low == 0 {
            Bound::Unbounded
        } else {
            Bound::Included(list[low].version.clone())
        };
        let upper = match list.get(high + 1) {
            Some(c) => Bound::Excluded(c.version.clone()),
            None => Bound::Unbounded,
        };
        Ok(VersionSet::between(lower, upper))
    }
}

/// Why no solution exists: the derivation of the failure from the dependencies.
#[derive(Debug)]
pub struct NoSolution {
    incompats: Vec<Incompat>,
    failure: usize,
    root: String,
}

impl NoSolution {
    /// The packages the derivation names (the root among them).
    pub fn packages(&self) -> BTreeSet<String> {
        let terms = self.derivation().into_iter().flat_map(|i| &i.terms);
        terms.map(|t| t.package.clone()).collect()
    }

    /// The lowest version of puy that a package version of the derivation needs, among those that
    /// need a newer one.
    pub fn lowest_toolchain(&self) -> Option<Version> {
        let needed = self
            .derivation()
            .into_iter()
            .filter_map(|i| match &i.cause {
                Cause::Toolchain(v) => Some(v),
                _ => None,
            });
        needed.min().cloned()
    }

    /// The incompatibilities the failure is derived from, with itself.
    fn derivation(&self) -> Vec<&Incompat> {
        let mut out = Vec::new();
        let mut stack = vec![self.failure];
        let mut seen = BTreeSet::new();
        while let Some(id) = stack.pop() {
            if !seen.insert(id) {
                continue;
            }
            let incompat = &self.incompats[id];
            out.push(incompat);
            if let Cause::Conflict(a, b) = &incompat.cause {
                stack.push(*a);
                stack.push(*b);
            }
        }
        out
    }

    /// The derivation as English lines, from the outside in (`docs/spec/packages.md` 5.4).
    pub fn text(&self) -> String {
        let mut r = Report {
            s: self,
            derivations: BTreeMap::new(),
            numbers: BTreeMap::new(),
            lines: Vec::new(),
        };
        let failure = &self.incompats[self.failure];
        if matches!(failure.cause, Cause::Conflict(..)) {
            r.count(self.failure);
            r.visit(self.failure, false);
        } else {
            r.lines.push((
                format!(
                    "Because {}, version solving failed.",
                    r.describe(self.failure)
                ),
                None,
            ));
        }
        let width = r
            .lines
            .iter()
            .filter_map(|(_, n)| *n)
            .max()
            .map_or(0, |n| format!("({n}) ").len());
        let mut out = Vec::new();
        for (line, n) in &r.lines {
            out.push(match n {
                _ if line.is_empty() => String::new(),
                Some(n) => format!("{:<width$}{line}", format!("({n}) ")),
                None => format!("{:width$}{line}", ""),
            });
        }
        out.join("\n")
    }

    /// The derivation as a JSON array of nodes, children before their parents
    /// (`docs/spec/packages.md` 5.4).
    pub fn json(&self) -> String {
        let mut ids = BTreeMap::new();
        let mut order = Vec::new();
        let mut stack = vec![(self.failure, false)];
        while let Some((id, expanded)) = stack.pop() {
            if ids.contains_key(&id) {
                continue;
            }
            match (&self.incompats[id].cause, expanded) {
                (Cause::Conflict(a, b), false) => {
                    stack.push((id, true));
                    stack.push((*b, false));
                    stack.push((*a, false));
                }
                _ => {
                    ids.insert(id, ids.len() + 1);
                    order.push(id);
                }
            }
        }
        let nodes: Vec<String> = order
            .iter()
            .map(|&id| {
                let incompat = &self.incompats[id];
                let (cause, required, children) = match &incompat.cause {
                    Cause::Root => ("root", None, vec![]),
                    Cause::Dependency => ("dependency", None, vec![]),
                    Cause::NoVersions => ("no-versions", None, vec![]),
                    Cause::Toolchain(v) => ("toolchain", Some(v), vec![]),
                    Cause::Conflict(a, b) => ("derived", None, vec![ids[a], ids[b]]),
                };
                let required =
                    required.map_or(String::new(), |v| format!(",\"required\":{}", json_string(&v.to_string())));
                let terms: Vec<String> = incompat
                    .terms
                    .iter()
                    .map(|t| {
                        format!(
                            "{{\"package\":{},\"range\":{},\"positive\":{}}}",
                            json_string(&t.package),
                            json_string(&t.set.to_range_string()),
                            t.positive
                        )
                    })
                    .collect();
                let children: Vec<String> = children.iter().map(|c: &usize| c.to_string()).collect();
                format!(
                    "{{\"id\":{},\"cause\":\"{cause}\"{required},\"terms\":[{}],\"children\":[{}]}}",
                    ids[&id],
                    terms.join(","),
                    children.join(",")
                )
            })
            .collect();
        format!("[{}]", nodes.join(","))
    }
}

/// Writes the explanation of a failure (the error reporting of the `pub` solver document).
struct Report<'a> {
    s: &'a NoSolution,
    /// How many times each incompatibility is used in the derivation
    derivations: BTreeMap<usize, usize>,
    /// The line numbers of the incompatibilities referred to later
    numbers: BTreeMap<usize, usize>,
    lines: Vec<(String, Option<usize>)>,
}

impl Report<'_> {
    fn incompat(&self, id: usize) -> &Incompat {
        &self.s.incompats[id]
    }

    fn derived(&self, id: usize) -> Option<(usize, usize)> {
        match self.incompat(id).cause {
            Cause::Conflict(a, b) => Some((a, b)),
            _ => None,
        }
    }

    fn count(&mut self, id: usize) {
        let n = self.derivations.entry(id).or_insert(0);
        *n += 1;
        if *n == 1
            && let Some((a, b)) = self.derived(id)
        {
            self.count(a);
            self.count(b);
        }
    }

    fn write(&mut self, id: usize, message: String, numbered: bool) {
        if numbered {
            let n = self.numbers.len() + 1;
            self.numbers.insert(id, n);
            self.lines.push((message, Some(n)));
        } else {
            self.lines.push((message, None));
        }
    }

    /// Whether both incompatibilities `id` is derived from are external.
    fn single_line(&self, id: usize) -> bool {
        self.derived(id)
            .is_some_and(|(a, b)| self.derived(a).is_none() && self.derived(b).is_none())
    }

    /// Whether a derived incompatibility used once, made from one derived and one external
    /// incompatibility, can be told in the same line as the one it leads to.
    fn collapsible(&self, id: usize) -> bool {
        if self.derivations[&id] > 1 {
            return false;
        }
        let Some((a, b)) = self.derived(id) else {
            return false;
        };
        match (self.derived(a).is_some(), self.derived(b).is_some()) {
            (true, false) => !self.numbers.contains_key(&a),
            (false, true) => !self.numbers.contains_key(&b),
            _ => false,
        }
    }

    fn visit(&mut self, id: usize, conclusion: bool) {
        let numbered = conclusion || self.derivations[&id] > 1;
        let conjunction = if conclusion || id == self.s.failure {
            "So,"
        } else {
            "And"
        };
        let this = self.describe(id);
        let (a, b) = self
            .derived(id)
            .expect("only derived incompatibilities are visited");
        match (self.derived(a).is_some(), self.derived(b).is_some()) {
            (true, true) => match (self.numbers.get(&a).copied(), self.numbers.get(&b).copied()) {
                (Some(la), Some(lb)) => {
                    let both = self.and(a, Some(la), b, Some(lb));
                    self.write(id, format!("Because {both}, {this}."), numbered);
                }
                (Some(line), None) | (None, Some(line)) => {
                    let (with, without) = if self.numbers.contains_key(&a) {
                        (a, b)
                    } else {
                        (b, a)
                    };
                    self.visit(without, false);
                    let with = self.describe(with);
                    self.write(
                        id,
                        format!("{conjunction} because {with} ({line}), {this}."),
                        numbered,
                    );
                }
                (None, None) => {
                    let single_a = self.single_line(a);
                    let single_b = self.single_line(b);
                    if single_a || single_b {
                        let (first, second) = if single_b { (a, b) } else { (b, a) };
                        self.visit(first, false);
                        self.visit(second, false);
                        self.write(id, format!("Thus, {this}."), numbered);
                    } else {
                        self.visit(a, true);
                        self.lines.push((String::new(), None));
                        self.visit(b, false);
                        let line = self.numbers[&a];
                        let first = self.describe(a);
                        self.write(
                            id,
                            format!("{conjunction} because {first} ({line}), {this}."),
                            numbered,
                        );
                    }
                }
            },
            (true, false) | (false, true) => {
                let (derived, external) = if self.derived(a).is_some() {
                    (a, b)
                } else {
                    (b, a)
                };
                if let Some(&line) = self.numbers.get(&derived) {
                    let both = self.and(external, None, derived, Some(line));
                    self.write(id, format!("Because {both}, {this}."), numbered);
                } else if self.collapsible(derived) {
                    let (da, db) = self
                        .derived(derived)
                        .expect("a collapsible incompatibility is derived");
                    let (inner, inner_external) = if self.derived(da).is_some() {
                        (da, db)
                    } else {
                        (db, da)
                    };
                    self.visit(inner, false);
                    let both = self.and(inner_external, None, external, None);
                    self.write(
                        id,
                        format!("{conjunction} because {both}, {this}."),
                        numbered,
                    );
                } else {
                    self.visit(derived, false);
                    let ext = self.describe(external);
                    self.write(
                        id,
                        format!("{conjunction} because {ext}, {this}."),
                        numbered,
                    );
                }
            }
            (false, false) => {
                let both = self.and(a, None, b, None);
                self.write(id, format!("Because {both}, {this}."), numbered);
            }
        }
    }

    /// Two incompatibilities in one clause, with their line numbers if they have them.
    fn and(&self, a: usize, la: Option<usize>, b: usize, lb: Option<usize>) -> String {
        if la.is_none()
            && lb.is_none()
            && let Some(s) = self.through(a, b).or_else(|| self.through(b, a))
        {
            return s;
        }
        let with_line = |id: usize, line: Option<usize>| match line {
            Some(n) => format!("{} ({n})", self.describe(id)),
            None => self.describe(id),
        };
        format!("{} and {}", with_line(a, la), with_line(b, lb))
    }

    /// `a depends on b which depends on c`, when `first` is a dependency on versions that all
    /// have the dependency `second`.
    fn through(&self, first: usize, second: usize) -> Option<String> {
        let (x, y) = (self.incompat(first), self.incompat(second));
        let (Cause::Dependency, Cause::Dependency) = (&x.cause, &y.cause) else {
            return None;
        };
        let ([depender, target], [middle, last]) = (x.terms.as_slice(), y.terms.as_slice()) else {
            return None;
        };
        if target.package != middle.package || !target.negate().satisfies(middle) {
            return None;
        }
        Some(format!(
            "{} depends on {} which depends on {}",
            self.subject(depender),
            self.target(target),
            self.target(last)
        ))
    }

    /// A term as the subject of a sentence (`every version of @acme/a`, `@acme/a >=1.2.0`).
    fn subject(&self, t: &Term) -> String {
        self.term_text(t, "every version of")
    }

    /// A term as the object of a sentence (`any version of @acme/a`, `@acme/a ^2.0.0`).
    fn target(&self, t: &Term) -> String {
        self.term_text(t, "any version of")
    }

    fn term_text(&self, t: &Term, all: &str) -> String {
        if t.package == self.s.root {
            t.package.clone()
        } else if t.set.holds_every_release() {
            format!("{all} {}", t.package)
        } else if let Some(v) = t.set.single_version() {
            format!("{} {v}", t.package)
        } else {
            format!("{} {}", t.package, t.set.to_range_string())
        }
    }

    /// One incompatibility as a clause.
    fn describe(&self, id: usize) -> String {
        let incompat = self.incompat(id);
        match (&incompat.cause, incompat.terms.as_slice()) {
            (Cause::Dependency, [depender, target]) if depender.positive && !target.positive => {
                format!(
                    "{} depends on {}",
                    self.subject(depender),
                    self.target(target)
                )
            }
            (Cause::NoVersions, [t]) if t.set.holds_every_release() => {
                format!("no versions of {} are available", t.package)
            }
            (Cause::NoVersions, [t]) => {
                format!(
                    "no versions of {} match {}",
                    t.package,
                    t.set.to_range_string()
                )
            }
            (Cause::Toolchain(required), [t]) => {
                format!("{} requires puy {required} or newer", self.subject(t))
            }
            _ if incompat.is_failure(&self.s.root) => "version solving failed".to_string(),
            (_, [t]) if t.positive => format!("{} is forbidden", self.subject(t)),
            (_, [t]) => format!("{} is required", self.subject(t)),
            (_, [x, y]) if x.positive != y.positive => {
                let (p, n) = if x.positive { (x, y) } else { (y, x) };
                format!("{} requires {}", self.subject(p), self.target(n))
            }
            (_, [x, y]) if x.positive => {
                format!(
                    "{} is incompatible with {}",
                    self.subject(x),
                    self.subject(y)
                )
            }
            (_, [x, y]) => format!(
                "either {} or {} is required",
                self.target(x),
                self.target(y)
            ),
            (_, terms) => {
                let positive: Vec<String> = terms
                    .iter()
                    .filter(|t| t.positive)
                    .map(|t| self.subject(t))
                    .collect();
                let negative: Vec<String> = terms
                    .iter()
                    .filter(|t| !t.positive)
                    .map(|t| self.target(t))
                    .collect();
                if negative.is_empty() {
                    format!("{} are incompatible", positive.join(" and "))
                } else if positive.is_empty() {
                    format!("one of {} is required", negative.join(" or "))
                } else {
                    format!(
                        "if {} then {}",
                        positive.join(" and "),
                        negative.join(" or ")
                    )
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::semver::parse_range;

    fn v(text: &str) -> Version {
        Version::parse(text).expect("a test version is valid")
    }

    /// Packages in memory: `(name, version, yanked, toolchain, [(dependency, range)])`.
    #[derive(Default)]
    struct Table {
        packages: BTreeMap<String, Vec<(Candidate, PackageVersion)>>,
    }

    impl Table {
        fn add(&mut self, name: &str, version: &str, deps: &[(&str, &str)]) -> &mut Self {
            self.add_full(name, version, false, None, deps)
        }

        fn add_full(
            &mut self,
            name: &str,
            version: &str,
            yanked: bool,
            toolchain: Option<&str>,
            deps: &[(&str, &str)],
        ) -> &mut Self {
            let info = PackageVersion {
                dependencies: deps_of(deps),
                toolchain: toolchain.map(v),
            };
            let candidate = Candidate {
                version: v(version),
                yanked,
            };
            self.packages
                .entry(name.to_string())
                .or_default()
                .push((candidate, info));
            self
        }
    }

    fn deps_of(deps: &[(&str, &str)]) -> Vec<(String, VersionSet)> {
        deps.iter()
            .map(|(n, r)| {
                (
                    n.to_string(),
                    parse_range(r).expect("a test range is valid"),
                )
            })
            .collect()
    }

    impl DependencyProvider for Table {
        type Error = ();
        fn versions(&mut self, package: &str) -> Result<Vec<Candidate>, ()> {
            Ok(self
                .packages
                .get(package)
                .map_or(Vec::new(), |l| l.iter().map(|(c, _)| c.clone()).collect()))
        }
        fn dependencies(&mut self, package: &str, version: &Version) -> Result<PackageVersion, ()> {
            let list = self.packages.get(package).expect("a listed package");
            Ok(list
                .iter()
                .find(|(c, _)| c.version == *version)
                .expect("a listed version")
                .1
                .clone())
        }
    }

    fn options() -> Options {
        Options {
            locked: BTreeMap::new(),
            upgrade: Upgrade::None,
            toolchain: v("1.0.0"),
        }
    }

    fn run(
        table: &mut Table,
        deps: &[(&str, &str)],
        options: &Options,
    ) -> Result<String, NoSolution> {
        let root = Root {
            name: "my-app".to_string(),
            version: v("0.1.0"),
            dependencies: deps_of(deps),
        };
        match resolve(table, &root, options) {
            Ok(map) => {
                check_solution(table, &root, &map);
                Ok(map
                    .iter()
                    .map(|(n, v)| format!("{n} {v}"))
                    .collect::<Vec<_>>()
                    .join(", "))
            }
            Err(ResolveError::NoSolution(e)) => Err(e),
            Err(ResolveError::Provider(())) => unreachable!("the table does not fail"),
        }
    }

    /// The invariants of a solution: every dependency of a chosen version (and of the root) is
    /// chosen, in its range.
    fn check_solution(table: &Table, root: &Root, map: &BTreeMap<String, Version>) {
        let mut needs = root.dependencies.clone();
        for (name, version) in map {
            let list = &table.packages[name];
            let (_, info) = list
                .iter()
                .find(|(c, _)| c.version == *version)
                .expect("a listed version");
            needs.extend(info.dependencies.iter().cloned());
        }
        for (name, range) in needs {
            let chosen = map
                .get(&name)
                .unwrap_or_else(|| panic!("{name} is not chosen"));
            assert!(
                range.contains(chosen),
                "{name} {chosen} is not in {}",
                range.to_range_string()
            );
        }
    }

    fn solve(table: &mut Table, deps: &[(&str, &str)]) -> String {
        run(table, deps, &options()).unwrap_or_else(|e| panic!("no solution:\n{}", e.text()))
    }

    fn fail(table: &mut Table, deps: &[(&str, &str)], options: &Options) -> NoSolution {
        match run(table, deps, options) {
            Ok(s) => panic!("solved: {s}"),
            Err(e) => e,
        }
    }

    // Two packages that share a dependency get a version in both ranges.
    #[test]
    fn shared_dependency_takes_both_ranges() {
        let mut t = Table::default();
        t.add("@acme/a", "1.0.0", &[("@acme/c", ">=1.1")])
            .add("@acme/b", "1.0.0", &[("@acme/c", "<1.3")])
            .add("@acme/c", "1.0.0", &[])
            .add("@acme/c", "1.1.0", &[])
            .add("@acme/c", "1.2.0", &[])
            .add("@acme/c", "1.3.0", &[]);
        let s = solve(&mut t, &[("@acme/a", "^1"), ("@acme/b", "^1")]);
        assert_eq!(s, "@acme/a 1.0.0, @acme/b 1.0.0, @acme/c 1.2.0");
    }

    // The newest version in range is chosen.
    #[test]
    fn newest_version_is_chosen() {
        let mut t = Table::default();
        t.add("@acme/a", "1.0.0", &[])
            .add("@acme/a", "1.4.0", &[])
            .add("@acme/a", "2.0.0", &[]);
        assert_eq!(solve(&mut t, &[("@acme/a", "^1.0")]), "@acme/a 1.4.0");
    }

    fn locked_table() -> Table {
        let mut t = Table::default();
        t.add("@acme/a", "1.0.0", &[])
            .add("@acme/a", "1.2.0", &[])
            .add("@acme/a", "1.4.0", &[])
            .add("@acme/b", "1.0.0", &[])
            .add("@acme/b", "1.1.0", &[]);
        t
    }

    fn locked(pairs: &[(&str, &str)]) -> BTreeMap<String, Version> {
        pairs.iter().map(|(n, x)| (n.to_string(), v(x))).collect()
    }

    // A version of the lock file in range is chosen before the newest one.
    #[test]
    fn locked_version_comes_first() {
        let mut t = locked_table();
        let o = Options {
            locked: locked(&[("@acme/a", "1.2.0"), ("@acme/b", "1.0.0")]),
            ..options()
        };
        let s = run(&mut t, &[("@acme/a", "^1"), ("@acme/b", "^1")], &o).expect("solved");
        assert_eq!(s, "@acme/a 1.2.0, @acme/b 1.0.0");
        // Out of range, the lock file is not followed
        let s = run(&mut t, &[("@acme/a", ">=1.3"), ("@acme/b", "^1")], &o).expect("solved");
        assert_eq!(s, "@acme/a 1.4.0, @acme/b 1.0.0");
    }

    // Upgrading ignores the lock file for every package or for the named ones.
    #[test]
    fn upgrade_takes_the_newest() {
        let mut t = locked_table();
        let lock = locked(&[("@acme/a", "1.2.0"), ("@acme/b", "1.0.0")]);
        let deps = [("@acme/a", "^1"), ("@acme/b", "^1")];
        let o = Options {
            locked: lock.clone(),
            upgrade: Upgrade::All,
            ..options()
        };
        assert_eq!(
            run(&mut t, &deps, &o).expect("solved"),
            "@acme/a 1.4.0, @acme/b 1.1.0"
        );
        let only = Upgrade::Only(["@acme/b".to_string()].into());
        let o = Options {
            locked: lock,
            upgrade: only,
            ..options()
        };
        assert_eq!(
            run(&mut t, &deps, &o).expect("solved"),
            "@acme/a 1.2.0, @acme/b 1.1.0"
        );
    }

    // A yanked version is chosen only when the lock file has it (and it is not upgraded).
    #[test]
    fn yanked_version_only_from_the_lock_file() {
        let mut t = Table::default();
        t.add("@acme/a", "1.0.0", &[])
            .add_full("@acme/a", "1.1.0", true, None, &[]);
        assert_eq!(solve(&mut t, &[("@acme/a", "^1")]), "@acme/a 1.0.0");
        let o = Options {
            locked: locked(&[("@acme/a", "1.1.0")]),
            ..options()
        };
        assert_eq!(
            run(&mut t, &[("@acme/a", "^1")], &o).expect("solved"),
            "@acme/a 1.1.0"
        );
        let o = Options {
            upgrade: Upgrade::All,
            ..o
        };
        assert_eq!(
            run(&mut t, &[("@acme/a", "^1")], &o).expect("solved"),
            "@acme/a 1.0.0"
        );
    }

    // A version that needs a newer puy is passed over.
    #[test]
    fn newer_toolchain_is_passed_over() {
        let mut t = Table::default();
        t.add_full("@acme/a", "1.0.0", false, Some("0.9.0"), &[])
            .add_full("@acme/a", "1.1.0", false, Some("1.0.0"), &[])
            .add_full("@acme/a", "1.2.0", false, Some("1.1.0"), &[]);
        assert_eq!(solve(&mut t, &[("@acme/a", "^1")]), "@acme/a 1.1.0");
    }

    // A prerelease is chosen only when the range names one.
    #[test]
    fn prerelease_needs_an_explicit_range() {
        let mut t = Table::default();
        t.add("@acme/a", "1.0.0", &[])
            .add("@acme/a", "1.1.0-beta.1", &[]);
        assert_eq!(solve(&mut t, &[("@acme/a", "^1")]), "@acme/a 1.0.0");
        assert_eq!(
            solve(&mut t, &[("@acme/a", "^1.1.0-beta")]),
            "@acme/a 1.1.0-beta.1"
        );
    }

    // A version whose dependency conflicts with an earlier choice is avoided while deciding
    // (`foo 1.1.0` needs `bar ^2`, which the root excludes).
    #[test]
    fn conflict_avoided_while_deciding() {
        let mut t = Table::default();
        t.add("foo", "1.0.0", &[])
            .add("foo", "1.1.0", &[("bar", "^2.0.0")])
            .add("bar", "1.0.0", &[])
            .add("bar", "1.1.0", &[])
            .add("bar", "2.0.0", &[]);
        assert_eq!(
            solve(&mut t, &[("foo", "^1.0.0"), ("bar", "^1.0.0")]),
            "bar 1.1.0, foo 1.0.0"
        );
    }

    // Conflict resolution learns that `foo 2.0.0` cannot be chosen and goes back to `foo 1.0.0`.
    #[test]
    fn conflict_resolution_backtracks() {
        let mut t = Table::default();
        t.add("foo", "1.0.0", &[])
            .add("foo", "2.0.0", &[("bar", "^1.0.0")])
            .add("bar", "1.0.0", &[("foo", "^1.0.0")]);
        assert_eq!(solve(&mut t, &[("foo", ">=1.0.0")]), "foo 1.0.0");
    }

    // Conflict resolution with a satisfier that only partly satisfies a term.
    #[test]
    fn conflict_resolution_with_partial_satisfier() {
        let mut t = Table::default();
        t.add("foo", "1.0.0", &[])
            .add("foo", "1.1.0", &[("left", "^1.0.0"), ("right", "^1.0.0")])
            .add("left", "1.0.0", &[("shared", ">=1.0.0")])
            .add("right", "1.0.0", &[("shared", "<2.0.0")])
            .add("shared", "2.0.0", &[])
            .add("shared", "1.0.0", &[("target", "^1.0.0")])
            .add("target", "2.0.0", &[])
            .add("target", "1.0.0", &[]);
        assert_eq!(
            solve(&mut t, &[("foo", "^1.0.0"), ("target", "^2.0.0")]),
            "foo 1.0.0, target 2.0.0"
        );
    }

    /// Checks the explanation of a failure, as text and as JSON.
    fn check_failure(e: &NoSolution, text: &str, json: &str) {
        assert_eq!(e.text(), text);
        assert_eq!(e.json(), json);
    }

    // A direct conflict: two dependencies need different majors of one package.
    #[test]
    fn direct_conflict_explained() {
        let mut t = Table::default();
        t.add("@acme/a", "1.0.0", &[("@acme/b", "^1.0.0")])
            .add("@acme/a", "1.2.0", &[("@acme/b", "^2.0.0")])
            .add("@acme/a", "1.3.0", &[("@acme/b", "^2.0.0")])
            .add("@acme/b", "1.0.0", &[])
            .add("@acme/b", "2.0.0", &[]);
        let e = fail(
            &mut t,
            &[("@acme/a", ">=1.2"), ("@acme/b", "^1.0.0")],
            &options(),
        );
        let text = concat!(
            "Because my-app depends on @acme/a >=1.2.0 which depends on @acme/b ^2.0.0, @acme/b ^2.0.0 is required.\n",
            "So, because my-app depends on @acme/b ^1.0.0, version solving failed.",
        );
        let json = concat!(
            "[",
            "{\"id\":1,\"cause\":\"dependency\",\"terms\":[{\"package\":\"@acme/a\",\"range\":\">=1.2.0\",\"positive\":true},{\"package\":\"@acme/b\",\"range\":\"^2.0.0\",\"positive\":false}],\"children\":[]},",
            "{\"id\":2,\"cause\":\"dependency\",\"terms\":[{\"package\":\"my-app\",\"range\":\"=0.1.0\",\"positive\":true},{\"package\":\"@acme/a\",\"range\":\">=1.2.0\",\"positive\":false}],\"children\":[]},",
            "{\"id\":3,\"cause\":\"derived\",\"terms\":[{\"package\":\"@acme/b\",\"range\":\"^2.0.0\",\"positive\":false}],\"children\":[1,2]},",
            "{\"id\":4,\"cause\":\"dependency\",\"terms\":[{\"package\":\"my-app\",\"range\":\"=0.1.0\",\"positive\":true},{\"package\":\"@acme/b\",\"range\":\"^1.0.0\",\"positive\":false}],\"children\":[]},",
            "{\"id\":5,\"cause\":\"derived\",\"terms\":[{\"package\":\"my-app\",\"range\":\"=0.1.0\",\"positive\":true}],\"children\":[3,4]}",
            "]",
        );
        check_failure(&e, text, json);
    }

    // A conflict through a dependency of a dependency.
    #[test]
    fn transitive_conflict_explained() {
        let mut t = Table::default();
        t.add("@acme/a", "1.0.0", &[("@acme/c", "^1.0.0")])
            .add("@acme/b", "1.0.0", &[("@acme/c", "^2.0.0")])
            .add("@acme/c", "1.0.0", &[])
            .add("@acme/c", "2.0.0", &[]);
        let e = fail(&mut t, &[("@acme/a", "^1"), ("@acme/b", "^1")], &options());
        let text = concat!(
            "Because every version of @acme/a depends on @acme/c ^1.0.0 and every version of @acme/b depends on @acme/c ^2.0.0, every version of @acme/a is incompatible with every version of @acme/b.\n",
            "So, because my-app depends on @acme/a ^1.0.0 and my-app depends on @acme/b ^1.0.0, version solving failed.",
        );
        let json = concat!(
            "[",
            "{\"id\":1,\"cause\":\"dependency\",\"terms\":[{\"package\":\"@acme/a\",\"range\":\"*\",\"positive\":true},{\"package\":\"@acme/c\",\"range\":\"^1.0.0\",\"positive\":false}],\"children\":[]},",
            "{\"id\":2,\"cause\":\"dependency\",\"terms\":[{\"package\":\"@acme/b\",\"range\":\"*\",\"positive\":true},{\"package\":\"@acme/c\",\"range\":\"^2.0.0\",\"positive\":false}],\"children\":[]},",
            "{\"id\":3,\"cause\":\"derived\",\"terms\":[{\"package\":\"@acme/a\",\"range\":\"*\",\"positive\":true},{\"package\":\"@acme/b\",\"range\":\"*\",\"positive\":true}],\"children\":[1,2]},",
            "{\"id\":4,\"cause\":\"dependency\",\"terms\":[{\"package\":\"my-app\",\"range\":\"=0.1.0\",\"positive\":true},{\"package\":\"@acme/a\",\"range\":\"^1.0.0\",\"positive\":false}],\"children\":[]},",
            "{\"id\":5,\"cause\":\"derived\",\"terms\":[{\"package\":\"@acme/b\",\"range\":\"*\",\"positive\":true}],\"children\":[3,4]},",
            "{\"id\":6,\"cause\":\"dependency\",\"terms\":[{\"package\":\"my-app\",\"range\":\"=0.1.0\",\"positive\":true},{\"package\":\"@acme/b\",\"range\":\"^1.0.0\",\"positive\":false}],\"children\":[]},",
            "{\"id\":7,\"cause\":\"derived\",\"terms\":[{\"package\":\"my-app\",\"range\":\"=0.1.0\",\"positive\":true}],\"children\":[5,6]}",
            "]",
        );
        check_failure(&e, text, json);
    }

    // No version of a dependency is in its range.
    #[test]
    fn no_versions_explained() {
        let mut t = Table::default();
        t.add("@acme/a", "1.0.0", &[("@acme/b", "^3.0.0")])
            .add("@acme/b", "1.0.0", &[])
            .add("@acme/b", "2.0.0", &[]);
        let e = fail(&mut t, &[("@acme/a", "^1")], &options());
        let text = concat!(
            "Because every version of @acme/a depends on @acme/b ^3.0.0 and no versions of @acme/b match ^3.0.0, every version of @acme/a is forbidden.\n",
            "So, because my-app depends on @acme/a ^1.0.0, version solving failed.",
        );
        let json = concat!(
            "[",
            "{\"id\":1,\"cause\":\"dependency\",\"terms\":[{\"package\":\"@acme/a\",\"range\":\"*\",\"positive\":true},{\"package\":\"@acme/b\",\"range\":\"^3.0.0\",\"positive\":false}],\"children\":[]},",
            "{\"id\":2,\"cause\":\"no-versions\",\"terms\":[{\"package\":\"@acme/b\",\"range\":\"^3.0.0\",\"positive\":true}],\"children\":[]},",
            "{\"id\":3,\"cause\":\"derived\",\"terms\":[{\"package\":\"@acme/a\",\"range\":\"*\",\"positive\":true}],\"children\":[1,2]},",
            "{\"id\":4,\"cause\":\"dependency\",\"terms\":[{\"package\":\"my-app\",\"range\":\"=0.1.0\",\"positive\":true},{\"package\":\"@acme/a\",\"range\":\"^1.0.0\",\"positive\":false}],\"children\":[]},",
            "{\"id\":5,\"cause\":\"derived\",\"terms\":[{\"package\":\"my-app\",\"range\":\"=0.1.0\",\"positive\":true}],\"children\":[3,4]}",
            "]",
        );
        check_failure(&e, text, json);
    }

    // A package no source has.
    #[test]
    fn missing_package_explained() {
        let mut t = Table::default();
        let e = fail(&mut t, &[("@acme/missing", "^1")], &options());
        let text = "Because no versions of @acme/missing match ^1.0.0 and my-app depends on @acme/missing ^1.0.0, version solving failed.";
        let json = concat!(
            "[",
            "{\"id\":1,\"cause\":\"no-versions\",\"terms\":[{\"package\":\"@acme/missing\",\"range\":\"^1.0.0\",\"positive\":true}],\"children\":[]},",
            "{\"id\":2,\"cause\":\"dependency\",\"terms\":[{\"package\":\"my-app\",\"range\":\"=0.1.0\",\"positive\":true},{\"package\":\"@acme/missing\",\"range\":\"^1.0.0\",\"positive\":false}],\"children\":[]},",
            "{\"id\":3,\"cause\":\"derived\",\"terms\":[{\"package\":\"my-app\",\"range\":\"=0.1.0\",\"positive\":true}],\"children\":[1,2]}",
            "]",
        );
        check_failure(&e, text, json);
    }

    // A range of every release (`*`, which holds no prerelease) reads as "any version".
    #[test]
    fn every_release_range_explained() {
        let mut t = Table::default();
        let e = fail(&mut t, &[("@acme/missing", "*")], &options());
        assert_eq!(
            e.text(),
            "Because no versions of @acme/missing are available and my-app depends on any version of @acme/missing, version solving failed."
        );
    }

    // Every version in range needs a newer puy.
    #[test]
    fn toolchain_explained() {
        let mut t = Table::default();
        t.add_full("@acme/a", "1.0.0", false, Some("0.9.0"), &[])
            .add_full("@acme/a", "1.3.0", false, Some("2.0.0"), &[])
            .add_full("@acme/a", "1.4.0", false, Some("2.0.0"), &[]);
        let e = fail(&mut t, &[("@acme/a", ">=1.3")], &options());
        let text = "Because @acme/a >=1.3.0 requires puy 2.0.0 or newer and my-app depends on @acme/a >=1.3.0, version solving failed.";
        let json = concat!(
            "[",
            "{\"id\":1,\"cause\":\"toolchain\",\"required\":\"2.0.0\",\"terms\":[{\"package\":\"@acme/a\",\"range\":\">=1.3.0\",\"positive\":true}],\"children\":[]},",
            "{\"id\":2,\"cause\":\"dependency\",\"terms\":[{\"package\":\"my-app\",\"range\":\"=0.1.0\",\"positive\":true},{\"package\":\"@acme/a\",\"range\":\">=1.3.0\",\"positive\":false}],\"children\":[]},",
            "{\"id\":3,\"cause\":\"derived\",\"terms\":[{\"package\":\"my-app\",\"range\":\"=0.1.0\",\"positive\":true}],\"children\":[1,2]}",
            "]",
        );
        check_failure(&e, text, json);
    }

    // The linear failure of the `pub` solver document: `foo` needs `bar ^2`, which needs a
    // `baz` the root excludes.
    #[test]
    fn linear_failure_explained() {
        let mut t = Table::default();
        t.add("foo", "1.0.0", &[("bar", "^2.0.0")])
            .add("bar", "2.0.0", &[("baz", "^3.0.0")])
            .add("baz", "1.0.0", &[])
            .add("baz", "3.0.0", &[]);
        let e = fail(&mut t, &[("foo", "^1.0.0"), ("baz", "^1.0.0")], &options());
        let text = concat!(
            "Because every version of foo depends on bar ^2.0.0 which depends on baz ^3.0.0, every version of foo requires baz ^3.0.0.\n",
            "So, because my-app depends on foo ^1.0.0 and my-app depends on baz ^1.0.0, version solving failed.",
        );
        let json = concat!(
            "[",
            "{\"id\":1,\"cause\":\"dependency\",\"terms\":[{\"package\":\"foo\",\"range\":\"*\",\"positive\":true},{\"package\":\"bar\",\"range\":\"^2.0.0\",\"positive\":false}],\"children\":[]},",
            "{\"id\":2,\"cause\":\"dependency\",\"terms\":[{\"package\":\"bar\",\"range\":\"*\",\"positive\":true},{\"package\":\"baz\",\"range\":\"^3.0.0\",\"positive\":false}],\"children\":[]},",
            "{\"id\":3,\"cause\":\"derived\",\"terms\":[{\"package\":\"foo\",\"range\":\"*\",\"positive\":true},{\"package\":\"baz\",\"range\":\"^3.0.0\",\"positive\":false}],\"children\":[1,2]},",
            "{\"id\":4,\"cause\":\"dependency\",\"terms\":[{\"package\":\"my-app\",\"range\":\"=0.1.0\",\"positive\":true},{\"package\":\"foo\",\"range\":\"^1.0.0\",\"positive\":false}],\"children\":[]},",
            "{\"id\":5,\"cause\":\"derived\",\"terms\":[{\"package\":\"baz\",\"range\":\"^3.0.0\",\"positive\":false}],\"children\":[3,4]},",
            "{\"id\":6,\"cause\":\"dependency\",\"terms\":[{\"package\":\"my-app\",\"range\":\"=0.1.0\",\"positive\":true},{\"package\":\"baz\",\"range\":\"^1.0.0\",\"positive\":false}],\"children\":[]},",
            "{\"id\":7,\"cause\":\"derived\",\"terms\":[{\"package\":\"my-app\",\"range\":\"=0.1.0\",\"positive\":true}],\"children\":[5,6]}",
            "]",
        );
        check_failure(&e, text, json);
    }

    // The branching failure of the `pub` solver document: both versions of `foo` fail, each
    // for its own reason, so the explanation refers back to a numbered line.
    #[test]
    fn branching_failure_explained() {
        let mut t = Table::default();
        t.add("foo", "1.0.0", &[("a", "^1.0.0"), ("b", "^1.0.0")])
            .add("foo", "1.1.0", &[("x", "^1.0.0"), ("y", "^1.0.0")])
            .add("a", "1.0.0", &[("b", "^2.0.0")])
            .add("b", "1.0.0", &[])
            .add("b", "2.0.0", &[])
            .add("x", "1.0.0", &[("y", "^2.0.0")])
            .add("y", "1.0.0", &[])
            .add("y", "2.0.0", &[]);
        let e = fail(&mut t, &[("foo", "^1.0.0")], &options());
        let text = concat!(
            "    Because foo <1.1.0 depends on a ^1.0.0 which depends on b ^2.0.0, foo <1.1.0 requires b ^2.0.0.\n",
            "(1) So, because foo <1.1.0 depends on b ^1.0.0, foo <1.1.0 is forbidden.\n",
            "\n",
            "    Because foo >=1.1.0 depends on x ^1.0.0 which depends on y ^2.0.0, foo >=1.1.0 requires y ^2.0.0.\n",
            "    And because foo >=1.1.0 depends on y ^1.0.0, foo >=1.1.0 is forbidden.\n",
            "    And because foo <1.1.0 is forbidden (1), every version of foo is forbidden.\n",
            "    So, because my-app depends on foo ^1.0.0, version solving failed.",
        );
        let json = concat!(
            "[",
            "{\"id\":1,\"cause\":\"dependency\",\"terms\":[{\"package\":\"foo\",\"range\":\"<1.1.0\",\"positive\":true},{\"package\":\"b\",\"range\":\"^1.0.0\",\"positive\":false}],\"children\":[]},",
            "{\"id\":2,\"cause\":\"dependency\",\"terms\":[{\"package\":\"a\",\"range\":\"*\",\"positive\":true},{\"package\":\"b\",\"range\":\"^2.0.0\",\"positive\":false}],\"children\":[]},",
            "{\"id\":3,\"cause\":\"dependency\",\"terms\":[{\"package\":\"foo\",\"range\":\"<1.1.0\",\"positive\":true},{\"package\":\"a\",\"range\":\"^1.0.0\",\"positive\":false}],\"children\":[]},",
            "{\"id\":4,\"cause\":\"derived\",\"terms\":[{\"package\":\"b\",\"range\":\"^2.0.0\",\"positive\":false},{\"package\":\"foo\",\"range\":\"<1.1.0\",\"positive\":true}],\"children\":[2,3]},",
            "{\"id\":5,\"cause\":\"derived\",\"terms\":[{\"package\":\"foo\",\"range\":\"<1.1.0\",\"positive\":true}],\"children\":[1,4]},",
            "{\"id\":6,\"cause\":\"dependency\",\"terms\":[{\"package\":\"x\",\"range\":\"*\",\"positive\":true},{\"package\":\"y\",\"range\":\"^2.0.0\",\"positive\":false}],\"children\":[]},",
            "{\"id\":7,\"cause\":\"dependency\",\"terms\":[{\"package\":\"foo\",\"range\":\">=1.1.0\",\"positive\":true},{\"package\":\"x\",\"range\":\"^1.0.0\",\"positive\":false}],\"children\":[]},",
            "{\"id\":8,\"cause\":\"derived\",\"terms\":[{\"package\":\"y\",\"range\":\"^2.0.0\",\"positive\":false},{\"package\":\"foo\",\"range\":\">=1.1.0\",\"positive\":true}],\"children\":[6,7]},",
            "{\"id\":9,\"cause\":\"dependency\",\"terms\":[{\"package\":\"foo\",\"range\":\">=1.1.0\",\"positive\":true},{\"package\":\"y\",\"range\":\"^1.0.0\",\"positive\":false}],\"children\":[]},",
            "{\"id\":10,\"cause\":\"derived\",\"terms\":[{\"package\":\"foo\",\"range\":\">=1.1.0\",\"positive\":true}],\"children\":[8,9]},",
            "{\"id\":11,\"cause\":\"derived\",\"terms\":[{\"package\":\"foo\",\"range\":\"*\",\"positive\":true}],\"children\":[5,10]},",
            "{\"id\":12,\"cause\":\"dependency\",\"terms\":[{\"package\":\"my-app\",\"range\":\"=0.1.0\",\"positive\":true},{\"package\":\"foo\",\"range\":\"^1.0.0\",\"positive\":false}],\"children\":[]},",
            "{\"id\":13,\"cause\":\"derived\",\"terms\":[{\"package\":\"my-app\",\"range\":\"=0.1.0\",\"positive\":true}],\"children\":[11,12]}",
            "]",
        );
        check_failure(&e, text, json);
    }

    /// Whether some choice of versions (or none) for `names` satisfies every dependency, trying
    /// them all.
    fn brute_force(t: &Table, root: &[(&str, &str)], names: &[&str], options: &Options) -> bool {
        let choices: Vec<Vec<Option<&(Candidate, PackageVersion)>>> = names
            .iter()
            .map(|n| {
                let list = t.packages.get(*n).map_or(&[][..], |l| l.as_slice());
                let usable = list.iter().filter(|(c, i)| {
                    (!c.yanked || options.locked.get(*n) == Some(&c.version))
                        && i.toolchain.as_ref().is_none_or(|x| *x <= options.toolchain)
                });
                std::iter::once(None).chain(usable.map(Some)).collect()
            })
            .collect();
        let mut index = vec![0; names.len()];
        loop {
            let pick = |name: &str| {
                let at = names.iter().position(|n| *n == name).expect("a known name");
                choices[at][index[at]].map(|(c, _)| &c.version)
            };
            let holds = |deps: &[(String, VersionSet)]| {
                deps.iter()
                    .all(|(d, r)| pick(d).is_some_and(|x| r.contains(x)))
            };
            let ok = holds(&deps_of(root))
                && (0..names.len()).all(|i| {
                    choices[i][index[i]].is_none_or(|(_, info)| holds(&info.dependencies))
                });
            if ok {
                return true;
            }
            let mut i = 0;
            loop {
                if i == names.len() {
                    return false;
                }
                index[i] += 1;
                if index[i] < choices[i].len() {
                    break;
                }
                index[i] = 0;
                i += 1;
            }
        }
    }

    // On generated registries, every solution satisfies all ranges (checked by `run`), and every
    // failure is explained down to the root and has no solution indeed.
    #[test]
    fn generated_registries_keep_the_invariants() {
        let mut seed: u64 = 0x2545_f491_4f6c_dd1d;
        let mut next = |n: u64| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed % n
        };
        let names = ["a", "b", "c", "d", "e"];
        let ranges = [
            "^1",
            "^2",
            ">=1.1",
            "<1.2",
            "~1.1",
            "*",
            "=2.0.0",
            ">=1.0, <2.1",
            "^2.0.0-beta",
        ];
        let versions = ["1.0.0", "1.1.0", "1.2.0", "2.0.0-beta", "2.0.0", "2.1.0"];
        for round in 0..300 {
            let mut t = Table::default();
            for name in names {
                for version in versions {
                    if next(3) == 0 {
                        continue;
                    }
                    let deps: Vec<(&str, &str)> = (0..next(3))
                        .map(|_| (names[next(5) as usize], ranges[next(9) as usize]))
                        .filter(|(d, _)| *d != name)
                        .collect();
                    let yanked = next(10) == 0;
                    let toolchain = (next(10) == 0).then_some("2.0.0");
                    t.add_full(name, version, yanked, toolchain, &deps);
                }
            }
            let root: Vec<(&str, &str)> = (0..1 + next(3))
                .map(|_| (names[next(5) as usize], ranges[next(9) as usize]))
                .collect();
            // Every other round locks some packages (yanked versions included)
            let mut locked = BTreeMap::new();
            if round % 2 == 1 {
                for name in names {
                    if next(2) == 0 {
                        locked.insert(name.to_string(), v(versions[next(6) as usize]));
                    }
                }
            }
            let o = Options {
                locked,
                ..options()
            };
            let solved = run(&mut t, &root, &o);
            if let Err(e) = &solved {
                assert!(
                    e.text().ends_with("version solving failed."),
                    "{round}:\n{}",
                    e.text()
                );
            }
            assert_eq!(
                solved.is_ok(),
                brute_force(&t, &root, &names, &o),
                "{round}"
            );
        }
    }
}
