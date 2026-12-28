//! The arguments and local variables of the frames in the report of an uncaught exception
//! (`docs/spec/exceptions.md` 7.3). Their texts are made when the exception is raised, as the
//! unwinding releases the frames before the report is written; an exception a handler is going to
//! keep gets none, which the handler tables and the variable information section (`docs/spec/
//! bytecode.md` 3.2, section 16) tell without running anything.

use super::heap::BadRef;
use super::report::FrameVars;
#[cfg(any(test, feature = "instrument"))]
use super::task::Frame;
use super::task::{is_boundary, tasks_unit_function};
use super::{DTOR_FN, FINALLY_HALT, Isolate, Slot, TASK_FN, display, frame_pos};
use crate::bytecode::vars::{CATCH_ALL, Then, VarInfo, VarsSection};
use crate::bytecode::{self, Module};
use std::sync::Arc;

/// The number of variables of a frame shown (the rest are counted).
const MAX_VARS: usize = 32;

/// What a variable is shown as before its first assignment.
const NOT_ASSIGNED: &str = "<not assigned>";

/// A frame a stack trace shows.
#[derive(Clone, Copy)]
struct Live {
    func: u32,
    base: usize,
    pc: u32,
}

impl Isolate {
    /// Puts the values of the variables of the running task's frames on the exception `x`, which
    /// is about to be raised from the instruction where the frames are and has a stack trace,
    /// unless a handler is going to keep it. A frame of the trace that has values keeps them; one
    /// that is no longer running (`x` was raised before) gets none.
    pub(super) fn record_vars(&mut self, x: Slot) -> Result<(), BadRef> {
        if !self.config.variable_dump || self.module.vars.is_none() {
            return Ok(());
        }
        self.record_vars_now(x)
    }

    #[cold]
    #[inline(never)]
    fn record_vars_now(&mut self, x: Slot) -> Result<(), BadRef> {
        let module = Arc::clone(&self.module);
        let Some(section) = &module.vars else {
            return Ok(());
        };
        let Some(trace) = self.heap.exc_trace(x)? else {
            return Ok(());
        };
        // Every running frame got its values at once
        let vars = trace.vars.as_ref();
        if vars.is_some_and(|v| matches!(v.frames.last(), Some(Some(_)))) {
            return Ok(());
        }
        // Still on its way to the handler found when it was raised (from a `finally` block, or
        // after a destructor)
        let task = self.sched.current;
        if vars
            .and_then(|v| v.keeper)
            .is_some_and(|(t, frame)| t == task && frame + 1 < self.task.frames.len())
        {
            return Ok(());
        }
        if let Some(frame) = self.keeper(&module, section, x)? {
            return self.heap.set_exc_keeper(x, Some((task, frame)));
        }
        let live = self.live_frames();
        let trace = self.heap.exc_trace(x)?.expect("looked at above");
        // The part of the running task, after the last boundary. Of the frames left out of the
        // trace, `gap` are in it, before the element `gap_at`
        let start = trace
            .frames
            .iter()
            .rposition(|f| is_boundary(f.0))
            .map_or(0, |k| k + 1);
        let before = match start {
            0 => 0,
            k => trace.frames[k - 1].1 as usize,
        };
        let gap = trace.omitted.saturating_sub(before);
        let gap_at = trace
            .frames
            .iter()
            .enumerate()
            .filter(|(_, f)| !is_boundary(f.0))
            .nth(16)
            .map_or(usize::MAX, |(k, _)| k);
        let mut found: Vec<(usize, FrameVars)> = Vec::new();
        for k in (start..trace.frames.len()).rev() {
            let depth = trace.frames.len() - 1 - k + if k < gap_at { gap } else { 0 };
            let Some(&fr) = live.get(depth) else {
                break;
            };
            let (func, line) = trace.frames[k];
            if fr.func != func {
                break;
            }
            found.push((k, self.frame_vars(&module, section, fr)));
            // Raised again from another line of this frame: the frames inside it are gone
            if module.funcs[func as usize].line_at(fr.pc) != line {
                break;
            }
        }
        self.heap.set_exc_vars(x, found)
    }

    /// The exception `x` is no longer on its way to the handler that was going to keep it: it got
    /// there, or went elsewhere. Raised again, it is looked at anew.
    pub(super) fn keeper_reached(&mut self, x: Slot) -> Result<(), BadRef> {
        if !self.config.variable_dump {
            return Ok(());
        }
        self.heap.set_exc_keeper(x, None)
    }

    /// The running task's frames shown in stack traces, outermost first.
    fn live_frames(&self) -> Vec<Live> {
        let last = self.task.frames.len().saturating_sub(1);
        self.task
            .frames
            .iter()
            .enumerate()
            .filter(|(_, f)| f.func < TASK_FN)
            .map(|(i, f)| Live {
                func: f.func,
                base: f.base as usize,
                pc: frame_pos(f, i == last),
            })
            .collect()
    }

    /// The position of the frame whose handler takes `x` and does not raise it again. The handlers
    /// of `Puy.Tasks` and `Puy.Isolates` do not count: they keep the exception of a task to raise
    /// it where the task is waited for. An exception that leaves the call of an extension or a
    /// destructor is looked for further out, where it goes on, unless `Halt` drops it.
    fn keeper(
        &self,
        module: &Module,
        section: &VarsSection,
        x: Slot,
    ) -> Result<Option<usize>, BadRef> {
        let ty = self.heap.exc_type(x)?;
        let last = self.task.frames.len().saturating_sub(1);
        for (i, fr) in self.task.frames.iter().enumerate().rev() {
            if fr.func == TASK_FN {
                return Ok(None);
            }
            if fr.func == DTOR_FN && self.heap.job_ends_exception(i) {
                return Ok(None);
            }
            let Some(f) = module.funcs.get(fr.func as usize) else {
                continue;
            };
            let pc = frame_pos(fr, i == last);
            let mut catches = section.funcs[fr.func as usize].catches.iter();
            for h in &f.handlers {
                if h.kind == bytecode::HANDLER_FINALLY {
                    // `Halt` drops what leaves a `finally` block it runs
                    let state = self.task.regs[fr.base as usize + h.reg as usize];
                    if h.in_handler(pc) && state == FINALLY_HALT {
                        return Ok(None);
                    }
                    continue;
                }
                let Some(clauses) = catches.next().filter(|_| h.in_body(pc)) else {
                    continue;
                };
                let takes = |c: u32| c == CATCH_ALL || self.heap.class_is(ty, c);
                match clauses.iter().find(|c| takes(c.ty)).map(|c| c.then) {
                    Some(Then::Keeps)
                        if !tasks_unit_function(&f.name)
                            && !f.name.starts_with("Puy.Isolates.") =>
                    {
                        return Ok(Some(i));
                    }
                    // What goes on from here is the exception it is the `InnerException` of
                    Some(Then::Wraps) => return Ok(None),
                    _ => {}
                }
            }
        }
        Ok(None)
    }

    /// The variables of the frame `fr` as the report shows them.
    fn frame_vars(&self, module: &Module, section: &VarsSection, fr: Live) -> FrameVars {
        let names = &module.funcs[fr.func as usize].locals;
        let shown: Vec<&VarInfo> = section.funcs[fr.func as usize]
            .vars
            .iter()
            .filter(|v| v.seen_at(fr.pc))
            .collect();
        let vars = shown
            .iter()
            .take(MAX_VARS)
            .map(|v| {
                let memory = display::Memory {
                    heap: &self.heap,
                    regs: &self.task.regs,
                    globals: &self.globals,
                };
                let name = names[v.local as usize].1.clone();
                (name, value_of(memory, module, fr, v, v.by_ref))
            })
            .collect();
        FrameVars {
            vars,
            omitted: shown.len().saturating_sub(MAX_VARS),
        }
    }
}

/// The text of the variable `v` of the frame `fr`, whose register holds a reference slot to it if
/// `by_ref`.
fn value_of(
    memory: display::Memory<'_>,
    module: &Module,
    fr: Live,
    v: &VarInfo,
    by_ref: bool,
) -> String {
    let reg = module.funcs[fr.func as usize].locals[v.local as usize].0;
    let slot = memory.regs.get(fr.base + reg as usize);
    let slot = slot.copied().unwrap_or(0);
    if v.unassigned_at(fr.pc) || (by_ref && slot == 0) {
        NOT_ASSIGNED.to_string()
    } else if by_ref {
        display::show_ref(memory, module.debug.as_ref(), slot, v.ty)
    } else {
        display::show(memory, module.debug.as_ref(), slot, v.ty)
    }
}

/// The names and the values of the arguments of the function of `frame`, which has just been
/// entered, in the order of their declarations (the trace; `docs/spec/trace.md` 2). Empty in a
/// module without the variable information section.
#[cfg(any(test, feature = "instrument"))]
pub(super) fn arguments(
    memory: display::Memory<'_>,
    module: &Module,
    frame: &Frame,
) -> Vec<(String, String)> {
    let Some(section) = &module.vars else {
        return Vec::new();
    };
    let f = &module.funcs[frame.func as usize];
    let fr = Live {
        func: frame.func,
        base: frame.base as usize,
        pc: 0,
    };
    // The arguments are in the first registers
    let vars = section.funcs[frame.func as usize].vars.iter();
    vars.filter(|v| f.locals[v.local as usize].0 < f.params)
        .map(|v| {
            let name = f.locals[v.local as usize].1.clone();
            (
                name,
                value_of(memory, module, fr, v, v.by_ref && !v.from_value),
            )
        })
        .collect()
}

/// The value the function of `frame` returns in the register `result` (its index in the memory), by
/// the instruction at `pc`, which runs next.
#[cfg(any(test, feature = "instrument"))]
pub(super) fn returned(
    memory: display::Memory<'_>,
    module: &Module,
    frame: &Frame,
    result: usize,
    pc: usize,
) -> Option<String> {
    let section = module.vars.as_ref()?;
    let f = &module.funcs[frame.func as usize];
    let fr = Live {
        func: frame.func,
        base: frame.base as usize,
        pc: pc as u32,
    };
    let mut vars = section.funcs[frame.func as usize].vars.iter();
    let var = vars.find(|v| fr.base + f.locals[v.local as usize].0 as usize == result)?;
    Some(value_of(memory, module, fr, var, false))
}
