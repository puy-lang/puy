//! The variable information section (section kind 16; `docs/spec/bytecode.md` 3.2): what the
//! report of an uncaught exception needs to show the arguments and local variables of the frames
//! (`docs/spec/exceptions.md` 7.3). Its entries, how they are written and read, their verification
//! (3.3) and their lines in the dump (5.2).

use super::{HANDLER_EXCEPT, LoadError, Module, Reader, Writer};

/// The type of a [`Catch`] that takes every exception.
pub const CATCH_ALL: u32 = u32::MAX;

/// The register holds a reference slot to the variable (a `var` parameter, a variable in a cell).
const FLAG_BY_REF: u32 = 1;
/// Of a variable by reference, an argument: the register holds the value itself where the
/// function is entered, until its first instructions put the value in a cell.
const FLAG_FROM_VALUE: u32 = 2;

/// The variable information section: an entry for each function of the table.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct VarsSection {
    pub funcs: Vec<FuncVars>,
}

/// The variables and the handlers of a function.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FuncVars {
    /// The variables shown, in declaration order.
    pub vars: Vec<VarInfo>,
    /// For each `try..except` of the handler table, in its order, the `on` clauses in order.
    pub catches: Vec<Vec<Catch>>,
}

/// A named variable of a function.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VarInfo {
    /// Its entry in the function's table of local names ([`super::Function::locals`]).
    pub local: u32,
    /// Its debug type number (section 14).
    pub ty: u32,
    pub by_ref: bool,
    /// The variable is an argument passed by value that a closure captures: only after the first
    /// instructions of the function is it `by_ref`; where it is entered, the register holds the
    /// value.
    pub from_value: bool,
    /// The code (word positions, without the end) the variable can be seen in: all of it, or the
    /// scope of an inline variable or of `E` of `on E`. Elsewhere the variable is left out.
    pub scope: (u32, u32),
    /// The code in `scope` no assignment of the variable reaches, in ascending order.
    pub unassigned: Vec<(u32, u32)>,
}

impl VarInfo {
    /// Whether the variable can be seen at the word position `pc`.
    pub fn seen_at(&self, pc: u32) -> bool {
        (self.scope.0..self.scope.1).contains(&pc)
    }

    /// Whether the variable has no value yet at the word position `pc`.
    pub fn unassigned_at(&self, pc: u32) -> bool {
        let i = self.unassigned.partition_point(|r| r.1 <= pc);
        self.unassigned.get(i).is_some_and(|r| r.0 <= pc)
    }
}

/// An `on` clause of a `try..except` (its `else` part or an `except` without `on` is the last,
/// of the type [`CATCH_ALL`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Catch {
    /// The type index of the class.
    pub ty: u32,
    pub then: Then,
}

/// What an `on` clause may do with the exception it took, by the statements written in it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Then {
    /// Nothing more: the exception ends there.
    Keeps,
    /// Raises it again (`raise;`), or raises a value that may be it (`raise E`).
    RaisesAgain,
    /// Raises another exception with it as the `InnerException` (`RaiseOuterException`).
    Wraps,
}

impl VarsSection {
    /// The bytes of the section (`docs/spec/bytecode.md` 3.2).
    pub(super) fn encode(&self) -> Vec<u8> {
        let mut w = Writer { buf: Vec::new() };
        w.u32(self.funcs.len() as u32);
        for f in &self.funcs {
            w.u32(f.vars.len() as u32);
            for v in &f.vars {
                w.u32(v.local);
                w.u32(v.ty);
                let by_ref = if v.by_ref { FLAG_BY_REF } else { 0 };
                w.u32(by_ref | if v.from_value { FLAG_FROM_VALUE } else { 0 });
                w.u32(v.scope.0);
                w.u32(v.scope.1);
                w.u32(v.unassigned.len() as u32);
                for (start, end) in &v.unassigned {
                    w.u32(*start);
                    w.u32(*end);
                }
            }
            w.u32(f.catches.len() as u32);
            for clauses in &f.catches {
                w.u32(clauses.len() as u32);
                for c in clauses {
                    w.u32(c.ty);
                    w.u32(match c.then {
                        Then::Keeps => 0,
                        Then::RaisesAgain => 1,
                        Then::Wraps => 2,
                    });
                }
            }
        }
        w.buf
    }

    /// Reads the section (`docs/spec/bytecode.md` 3.2).
    pub(super) fn decode(buf: &[u8]) -> Result<VarsSection, LoadError> {
        let mut r = Reader { buf, pos: 0 };
        let n = r.count("function variables")?;
        let mut funcs = Vec::with_capacity(n);
        for k in 0..n {
            let mut f = FuncVars::default();
            for _ in 0..r.count("variable")? {
                let (local, ty, flags) = (r.u32()?, r.u32()?, r.u32()?);
                if flags & !(FLAG_BY_REF | FLAG_FROM_VALUE) != 0 || flags == FLAG_FROM_VALUE {
                    return Err(bad(k));
                }
                let scope = (r.u32()?, r.u32()?);
                let mut unassigned = Vec::new();
                for _ in 0..r.count("unassigned range")? {
                    unassigned.push((r.u32()?, r.u32()?));
                }
                f.vars.push(VarInfo {
                    local,
                    ty,
                    by_ref: flags & FLAG_BY_REF != 0,
                    from_value: flags & FLAG_FROM_VALUE != 0,
                    scope,
                    unassigned,
                });
            }
            for _ in 0..r.count("handler")? {
                let mut clauses = Vec::new();
                for _ in 0..r.count("handler clause")? {
                    let ty = r.u32()?;
                    let then = match r.u32()? {
                        0 => Then::Keeps,
                        1 => Then::RaisesAgain,
                        2 => Then::Wraps,
                        _ => return Err(bad(k)),
                    };
                    clauses.push(Catch { ty, then });
                }
                f.catches.push(clauses);
            }
            funcs.push(f);
        }
        Ok(VarsSection { funcs })
    }
}

/// The error of a malformed entry.
fn bad(func: usize) -> LoadError {
    LoadError::Invalid(format!(
        "the variable information of function {func} is malformed"
    ))
}

impl Module {
    /// The checks of the variable information section (`docs/spec/bytecode.md` 3.3): an entry for
    /// each function, which has no inlined call; the local names and the debug types exist, the
    /// scopes are within the code and the ranges in order within them, and each `try..except` has
    /// its clauses.
    pub(super) fn verify_vars(&self) -> Result<(), LoadError> {
        let Some(s) = &self.vars else {
            return Ok(());
        };
        if s.funcs.len() != self.funcs.len() {
            return Err(LoadError::Invalid(
                "the variable information is not that of the functions".into(),
            ));
        }
        for (k, (v, f)) in s.funcs.iter().zip(&self.funcs).enumerate() {
            let vars_ok = v.vars.iter().all(|x| {
                let (mut from, scope_end) = x.scope;
                from < scope_end
                    && scope_end as usize <= f.code.len()
                    && (x.local as usize) < f.locals.len()
                    && self.debug.as_ref().is_some_and(|d| d.entry(x.ty).is_some())
                    && x.unassigned.iter().all(|&(start, end)| {
                        let ok = from <= start && start < end && end <= scope_end;
                        from = end;
                        ok
                    })
            });
            let excepts = f.handlers.iter().filter(|h| h.kind == HANDLER_EXCEPT);
            if !vars_ok || v.catches.len() != excepts.count() || !f.inlines.is_empty() {
                return Err(bad(k));
            }
        }
        Ok(())
    }
}

/// The `.vars` lines of the dump (`docs/spec/bytecode.md` 5.2).
pub(super) fn disassemble(m: &Module, s: &VarsSection, out: &mut String) {
    out.push_str(".vars\n");
    for (k, f) in s.funcs.iter().enumerate() {
        if f.vars.is_empty() && f.catches.is_empty() {
            continue;
        }
        out.push_str(&format!("  func {k}\n"));
        for v in &f.vars {
            let name = m.funcs[k]
                .locals
                .get(v.local as usize)
                .map_or("?", |l| l.1.as_str());
            out.push_str(&format!("    {name}: dt{}", v.ty));
            if v.by_ref {
                out.push_str(" ref");
            }
            if v.from_value {
                out.push_str(" from value");
            }
            if v.scope != (0, m.funcs[k].code.len() as u32) {
                let (start, end) = v.scope;
                out.push_str(&format!(" scope {start:04x}..{end:04x}"));
            }
            for (i, (start, end)) in v.unassigned.iter().enumerate() {
                let head = if i == 0 { " unassigned " } else { "," };
                out.push_str(&format!("{head}{start:04x}..{end:04x}"));
            }
            out.push('\n');
        }
        for clauses in &f.catches {
            let texts: Vec<String> = clauses
                .iter()
                .map(|c| {
                    let ty = match c.ty {
                        CATCH_ALL => "all".to_string(),
                        t => format!("t{t}"),
                    };
                    ty + match c.then {
                        Then::Keeps => "",
                        Then::RaisesAgain => " again",
                        Then::Wraps => " wraps",
                    }
                })
                .collect();
            out.push_str(format!("    except {}", texts.join(", ")).trim_end());
            out.push('\n');
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::source::MemorySourceProvider;

    /// The module of a program compiled for showing the variables: a routine with a `var`
    /// parameter, a local assigned late, and a `try..except` with two clauses.
    fn module() -> Module {
        let src = "program T;
                   uses System.SysUtils;
                   procedure P(var A: Integer);
                   var B: Integer;
                   begin
                     try
                       B := A + 1;
                       A := B;
                     except
                       on E: EConvertError do raise;
                       on E: Exception do WriteLn(E.Message);
                     end;
                   end;
                   var X: Integer;
                   begin
                     P(X);
                   end.";
        let mut provider = MemorySourceProvider::new();
        let mut options = crate::driver::test_options();
        options.variable_dump = true;
        let out = crate::driver::compile("t.pas", src.as_bytes().to_vec(), &mut provider, &options);
        out.stages.module.expect("a module")
    }

    /// The number of the function `T.P`.
    fn p(m: &Module) -> usize {
        m.funcs
            .iter()
            .position(|f| f.name == "T.P")
            .expect("`T.P` is in the module")
    }

    // The section is written and read back as it was (bytecode.md 3.2).
    #[test]
    fn section_round_trips() {
        let m = module();
        let bytes = m.encode(crate::VERSION).expect("a small module");
        let back = Module::decode(&bytes, crate::VERSION).expect("valid");
        assert_eq!(back.vars, m.vars);
        let vars = &m.vars.as_ref().expect("the section").funcs[p(&m)];
        assert_eq!(vars.catches[0].len(), 2);
        assert!(vars.vars[0].by_ref && !vars.vars[1].by_ref);
    }

    // The loading rejects numbers outside the tables, ranges that overlap or leave the code, and
    // entries that do not match the functions or their handlers (bytecode.md 3.3).
    #[test]
    fn verify_rejects_malformed_entries() {
        type Break = fn(&mut VarsSection, usize);
        let cases: [(&str, Break); 9] = [
            ("a missing function", |s, _| {
                s.funcs.pop();
            }),
            ("a local name out of range", |s, p| {
                s.funcs[p].vars[0].local = 1000
            }),
            ("debug type 0", |s, p| s.funcs[p].vars[0].ty = 0),
            ("an empty scope", |s, p| {
                s.funcs[p].vars[1].scope = (2, 2);
                s.funcs[p].vars[1].unassigned.clear();
            }),
            ("a scope past the code", |s, p| {
                s.funcs[p].vars[0].scope = (0, 100_000)
            }),
            ("a range before the scope", |s, p| {
                s.funcs[p].vars[0].scope.0 = 1;
                s.funcs[p].vars[0].unassigned = vec![(0, 2)];
            }),
            ("overlapping ranges", |s, p| {
                s.funcs[p].vars[0].unassigned = vec![(0, 2), (1, 3)]
            }),
            ("a range past the code", |s, p| {
                s.funcs[p].vars[0].unassigned = vec![(0, 100_000)]
            }),
            ("a handler without clauses", |s, p| {
                s.funcs[p].catches.pop();
            }),
        ];
        for (what, break_it) in cases {
            let mut m = module();
            let p = p(&m);
            break_it(m.vars.as_mut().expect("the section"), p);
            assert!(
                matches!(m.verify(), Err(LoadError::Invalid(ref e)) if e.contains("variable information")),
                "{what}"
            );
        }
    }

    // An argument a closure captures says that its register starts with the value; that flag alone,
    // and an unknown one, are not read (bytecode.md 3.2).
    #[test]
    fn captured_arguments_start_as_values() {
        let var = |by_ref, from_value| VarInfo {
            local: 0,
            ty: 1,
            by_ref,
            from_value,
            scope: (0, 1),
            unassigned: vec![],
        };
        let section = |v| VarsSection {
            funcs: vec![FuncVars {
                vars: vec![v],
                catches: vec![],
            }],
        };
        let captured = section(var(true, true));
        let mut bytes = captured.encode();
        assert_eq!(VarsSection::decode(&bytes).expect("valid"), captured);
        assert!(VarsSection::decode(&section(var(false, true)).encode()).is_err());
        // The flags are the fifth number
        bytes[16] = 4;
        assert!(VarsSection::decode(&bytes).is_err());
    }

    // The scope and the ranges do not hold their end.
    #[test]
    fn ranges_exclude_their_end() {
        let v = VarInfo {
            local: 0,
            ty: 1,
            by_ref: false,
            from_value: false,
            scope: (1, 7),
            unassigned: vec![(2, 4), (6, 7)],
        };
        let at: Vec<u32> = (0..9).filter(|&pc| v.unassigned_at(pc)).collect();
        assert_eq!(at, [2, 3, 6]);
        let at: Vec<u32> = (0..9).filter(|&pc| v.seen_at(pc)).collect();
        assert_eq!(at, [1, 2, 3, 4, 5, 6]);
    }
}
