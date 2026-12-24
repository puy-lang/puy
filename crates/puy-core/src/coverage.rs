//! The coverage of the lines of a package's units (`docs/spec/test.md` 16): what the driver knows
//! about a module compiled for it ([`CoverageMap`]), and the counts of the lines made from what
//! the probes of a run counted. No I/O: `puy test` writes the reports.

use std::collections::{BTreeMap, HashMap, HashSet};

use crate::bytecode::{Module, decode_at, op};
use crate::ir;
use crate::sema::hir::{Program, RoutineId};

/// What a module compiled with `CompileOptions::coverage` measures.
#[derive(Debug, Clone, Default)]
pub struct CoverageMap {
    /// The paths of the measured units (from the package root), in the order of the module.
    pub files: Vec<String>,
    routines: Vec<MeasuredRoutine>,
    /// The generic routines of the measured units without an instantiation: they have no code to
    /// count.
    pub uninstantiated: Vec<UninstantiatedRoutine>,
}

/// A generic routine no instantiation was made of.
#[derive(Debug, Clone)]
pub struct UninstantiatedRoutine {
    /// Index into [`CoverageMap::files`].
    pub file: usize,
    pub name: String,
}

/// A routine as written: of a generic one, the functions of all its instantiations.
#[derive(Debug, Clone)]
struct MeasuredRoutine {
    name: String,
    /// Index into [`CoverageMap::files`].
    file: usize,
    line: u32,
    funcs: Vec<MeasuredFunction>,
}

#[derive(Debug, Clone)]
struct MeasuredFunction {
    /// Index into the function table; `None` for a function of a module that is not run
    /// ([`CoverageMap::add_not_run`]).
    func: Option<u32>,
    /// The markers of the statements: (word position, line).
    marks: Vec<(u32, u32)>,
}

/// The counts of a file.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FileCoverage {
    /// The path from the package root.
    pub path: String,
    /// How many times each line with a statement ran, by line.
    pub lines: BTreeMap<u32, u64>,
    /// The routines in the order of their lines.
    pub routines: Vec<RoutineCoverage>,
}

/// The counts of a routine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoutineCoverage {
    /// The full name (of a generic routine, with its type parameters).
    pub name: String,
    pub line: u32,
    /// How many times it was called.
    pub calls: u64,
}

impl FileCoverage {
    /// How many of the lines ran.
    pub fn lines_run(&self) -> usize {
        self.lines.values().filter(|&&n| n > 0).count()
    }

    /// The lines that did not run, as ranges of lines (both ends included): two lines are in one
    /// range when no line that ran is between them.
    pub fn not_run(&self) -> Vec<(u32, u32)> {
        let mut out: Vec<(u32, u32)> = Vec::new();
        let mut open = false;
        for (&line, &n) in &self.lines {
            if n > 0 {
                open = false;
                continue;
            }
            match out.last_mut() {
                Some(last) if open => last.1 = line,
                _ => out.push((line, line)),
            }
            open = true;
        }
        out
    }
}

impl CoverageMap {
    /// The map of `module`, generated from `ir` and `p` with a function for each of `ir`'s.
    pub(crate) fn new(p: &Program, ir: &ir::Module, module: &Module) -> CoverageMap {
        assert_eq!(
            ir.funcs.len(),
            module.funcs.len(),
            "a measured module keeps its functions apart"
        );
        let mut map = CoverageMap::default();
        // The file of each measured unit
        let mut file_of: HashMap<u32, usize> = HashMap::new();
        for (k, u) in p.units.iter().enumerate() {
            if u.measured {
                file_of.insert(k as u32, map.files.len());
                map.files.push(module.units[k].path.clone());
            }
        }
        let function = |func: u32| {
            let f = &module.funcs[func as usize];
            let mut marks = Vec::new();
            let mut pos = 0;
            while pos < f.code.len() {
                let (opc, _, _, _, len) = decode_at(&f.code, pos);
                if opc == op::NOP {
                    marks.push((pos as u32, f.line_at(pos as u32)));
                }
                pos += len;
            }
            MeasuredFunction {
                func: Some(func),
                marks,
            }
        };
        for (k, u) in ir.units.iter().enumerate() {
            let Some(&file) = file_of.get(&(k as u32)) else {
                continue;
            };
            for func in u.init.into_iter().chain(u.fini) {
                let f = function(func);
                map.routines.push(MeasuredRoutine {
                    name: module.funcs[func as usize].name.clone(),
                    file,
                    line: f.marks.first().map_or(1, |m| m.1),
                    funcs: vec![f],
                });
            }
        }
        // By the routine as written: the generic one for those copied from it
        let mut written: HashMap<RoutineId, usize> = HashMap::new();
        for &r in &p.measured {
            let origin = p.origins.get(&r);
            let func = ir.func_index[r.0 as usize];
            let f = function(func);
            let at = *written
                .entry(origin.map_or(r, |o| o.def))
                .or_insert_with(|| {
                    let routine = &p.routines[r.0 as usize];
                    map.routines.push(MeasuredRoutine {
                        name: match origin {
                            Some(o) => o.generic_name.clone(),
                            None => module.funcs[func as usize].name.clone(),
                        },
                        file: file_of[&routine.unit],
                        line: ir.name_lines[func as usize],
                        funcs: Vec::new(),
                    });
                    map.routines.len() - 1
                });
            map.routines[at].funcs.push(f);
        }
        let made: HashSet<RoutineId> = p.instance_order.iter().copied().collect();
        for (i, r) in p.routines.iter().enumerate() {
            let id = RoutineId(i as u32);
            if let Some(&file) = file_of.get(&r.unit)
                && r.generic
                && r.instance.is_none()
                && r.parent.is_none()
                && !r.is_abstract
                && !r.native
                && !made.contains(&id)
                && !written.contains_key(&id)
            {
                // As in `GenericOrigin::generic_name`
                let name = format!("{}.{}", p.units[r.unit as usize].name, r.name);
                map.uninstantiated.push(UninstantiatedRoutine {
                    file,
                    name: name.replace(", ", ","),
                });
            }
        }
        map
    }

    /// Adds what only `other`, the map of a module that is not run, has: its other units, and in
    /// the units of both, the generic routines only it has an instantiation of. All count as not
    /// run.
    pub fn add_not_run(&mut self, other: CoverageMap) {
        let file_at: Vec<(usize, bool)> = other
            .files
            .into_iter()
            .map(|path| match self.files.iter().position(|p| *p == path) {
                Some(k) => (k, true),
                None => {
                    self.files.push(path);
                    (self.files.len() - 1, false)
                }
            })
            .collect();
        let have: HashSet<(usize, String)> = self
            .routines
            .iter()
            .map(|r| (r.file, r.name.clone()))
            .collect();
        for mut r in other.routines {
            r.file = file_at[r.file].0;
            if have.contains(&(r.file, r.name.clone())) {
                continue;
            }
            for f in &mut r.funcs {
                f.func = None;
            }
            self.uninstantiated
                .retain(|u| u.file != r.file || u.name != r.name);
            self.routines.push(r);
        }
        for mut u in other.uninstantiated {
            let (file, both) = file_at[u.file];
            if !both {
                u.file = file;
                self.uninstantiated.push(u);
            }
        }
    }

    /// Whether each function of a module with `funcs` functions is measured: the ones whose
    /// instructions the probes count.
    pub fn functions(&self, funcs: usize) -> Vec<bool> {
        let mut out = vec![false; funcs];
        for func in self
            .routines
            .iter()
            .flat_map(|r| &r.funcs)
            .filter_map(|f| f.func)
        {
            out[func as usize] = true;
        }
        out
    }

    /// The counts of the files, in the order of [`CoverageMap::files`], from the calls of each
    /// function and how many times the instruction at each of its word positions ran (nothing for
    /// a function that did not run).
    ///
    /// A line counts as many times as the marker on it that ran the most in a function, and those
    /// of several functions are added (`docs/spec/test.md` 16.2).
    pub fn report(&self, calls: &[u64], words: &[Vec<u64>]) -> Vec<FileCoverage> {
        let mut files: Vec<FileCoverage> = self
            .files
            .iter()
            .map(|path| FileCoverage {
                path: path.clone(),
                ..FileCoverage::default()
            })
            .collect();
        for r in &self.routines {
            let file = &mut files[r.file];
            for f in &r.funcs {
                let counts = f.func.and_then(|func| words.get(func as usize));
                let mut most: BTreeMap<u32, u64> = BTreeMap::new();
                for &(pos, line) in &f.marks {
                    let n = counts.and_then(|c| c.get(pos as usize)).copied();
                    let most = most.entry(line).or_default();
                    *most = n.unwrap_or(0).max(*most);
                }
                for (line, n) in most {
                    *file.lines.entry(line).or_default() += n;
                }
            }
            file.routines.push(RoutineCoverage {
                name: r.name.clone(),
                line: r.line,
                calls: r
                    .funcs
                    .iter()
                    .filter_map(|f| calls.get(f.func? as usize))
                    .sum(),
            });
        }
        for f in &mut files {
            f.routines
                .sort_by(|a, b| (a.line, &a.name).cmp(&(b.line, &b.name)));
        }
        files
    }
}
