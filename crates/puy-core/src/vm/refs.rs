//! The reference counts a trace follows (`--trace-refs`; `docs/spec/trace.md` 2,
//! `docs/design/instrumentation.md` 3.6). The heap tells nothing: the instances of the classes
//! asked for are in a table, whose counts are compared with the heap's before every instruction
//! that runs in the instrumented loop. What changed is of the instruction before.

use std::collections::HashMap;
use std::sync::Arc;

use super::display::instance_name;
use super::ext::CALLBACK_FN;
use super::heap::Heap;
use super::probe::Look;
use super::task::Frame;
use super::trace::Tracing;
use super::{DTOR_FN, Slot, frame_pos, user_place, visible_in, visible_outward};
use crate::bytecode::{self, Module, op};

/// The most instances watched at a time in an isolate: every instruction looks at them all.
pub(super) const MAX_WATCHED: usize = 64;

/// What a record tells of an instance.
pub(super) struct RefChange<'a> {
    /// As the values are shown: the class's declared name and the number of the handle.
    pub object: &'a str,
    /// The class, by type index.
    pub class: u32,
    /// The count before, if it changed.
    pub from: Option<u32>,
    /// The count. `None`: the class is managed by hand.
    pub to: Option<u32>,
    pub state: Option<RefState>,
    /// The function and the line that made the change, if one did.
    pub place: Option<(u32, u32)>,
    /// The isolate is in its finishing stage: without a place, the VM made the change there.
    pub ending: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum RefState {
    Created,
    Freed,
    /// Still there when the isolate ended.
    Left,
}

impl RefState {
    pub(super) fn name(self) -> &'static str {
        match self {
            RefState::Created => "created",
            RefState::Freed => "freed",
            RefState::Left => "left",
        }
    }
}

struct Watched {
    handle: Slot,
    class: u32,
    object: String,
    /// As last seen. `None`: the class is managed by hand.
    count: Option<u32>,
    /// The last reference was let go of: the instance is being destroyed.
    dying: bool,
}

/// An instruction that ran.
#[derive(Clone, Copy)]
struct At {
    /// The number of frames below its own.
    below: usize,
    func: u32,
    pc: u32,
    /// The frame itself makes the changes, as it is left, and not the call inlined at `pc`.
    leaving: bool,
}

/// Where a task is.
#[derive(Default)]
struct Position {
    /// The last instruction. `None`: none yet, or the VM works by itself.
    at: Option<At>,
    /// The boundary frames of the destruction procedure and of callbacks, by their positions in
    /// the frames, and the instruction each works for.
    works: Vec<(usize, Option<At>)>,
}

/// The table of one isolate.
pub(super) struct RefWatch {
    /// The classes watched, by type index.
    classes: Arc<[bool]>,
    watched: Vec<Watched>,
    /// The instances the VM made since the last look, other than by `New` and `NewOf`.
    made: Vec<Slot>,
    /// The register (its index in the memory) the instruction that runs puts a new instance in,
    /// and what it held before.
    making: Option<(usize, Slot)>,
    now: Position,
    /// `now` of the tasks that do not run.
    parked: HashMap<u64, Position>,
    /// How many instances were not watched, as the table was full.
    skipped: u64,
    ending: bool,
    /// The finishing stage is over but for what the isolate itself holds.
    finished: bool,
}

impl RefWatch {
    pub(super) fn new(classes: Arc<[bool]>) -> RefWatch {
        RefWatch {
            classes,
            watched: Vec::new(),
            made: Vec::new(),
            making: None,
            now: Position::default(),
            parked: HashMap::new(),
            skipped: 0,
            ending: false,
            finished: false,
        }
    }

    /// The VM made the instance `h`, in the instruction that runs.
    pub(super) fn made(&mut self, h: Slot) {
        self.made.push(h);
    }

    /// Writes what changed since the last look.
    pub(super) fn look(&mut self, module: &Module, look: Look<'_>, trace: &mut Tracing) {
        let frames = look.frames;
        // What works for an instruction is over: that one goes on
        while let Some(&(i, at)) = self.now.works.last()
            && frames.get(i).is_none_or(|f| !is_work(f))
        {
            self.now.works.pop();
            self.now.at = at;
        }
        self.compare(module, look, trace);
        // One instruction puts at most a boundary and the function it calls on top
        let top = frames.len().saturating_sub(2);
        for (i, f) in frames.iter().enumerate().skip(top) {
            if is_work(f) && self.now.works.last().is_none_or(|w| w.0 < i) {
                self.now.works.push((i, self.now.at));
            }
        }
        if frames.last().is_some_and(is_work)
            && let Some(&(_, at)) = self.now.works.last()
        {
            self.now.at = at;
        }
    }

    /// The top frame, at `pc`, lets go of what it holds. Everything before was looked at.
    pub(super) fn leaves(&mut self, look: Look<'_>, pc: u32) {
        self.is_at(look, pc, true);
    }

    fn is_at(&mut self, look: Look<'_>, pc: u32, leaving: bool) {
        self.now.at = look.frames.last().map(|top| At {
            below: look.frames.len() - 1,
            func: top.func,
            pc,
            leaving,
        });
    }

    /// The instruction at `pc` of the top frame runs next. Everything before was looked at.
    pub(super) fn runs(&mut self, module: &Module, look: Look<'_>, pc: usize) {
        self.is_at(look, pc as u32, false);
        let Some(top) = look.frames.last() else {
            return;
        };
        let code = &module.funcs[top.func as usize].code;
        if matches!(
            bytecode::word_op(code[pc]),
            op::word::NEW | op::word::INTRINSIC | op::word::WIDE
        ) {
            let (opc, a, _, c, _) = bytecode::decode_at(code, pc);
            if opc == op::NEW || (opc == op::INTRINSIC && c == u32::from(op::intr::NEW_OF)) {
                let r = top.base as usize + a as usize;
                self.making = look.memory.regs.get(r).map(|&old| (r, old));
            }
        }
    }

    /// The VM works by itself from now on, in the finishing stage.
    pub(super) fn ends(&mut self, finished: bool) {
        self.now.at = None;
        self.ending = true;
        self.finished |= finished;
    }

    /// The task numbered `to` runs instead of the one numbered `from`, which is over if `ended`.
    pub(super) fn switch(&mut self, from: u64, to: u64, ended: bool) {
        let next = self.parked.remove(&to).unwrap_or_default();
        let prev = std::mem::replace(&mut self.now, next);
        if !ended {
            self.parked.insert(from, prev);
        }
    }

    /// The isolate is over: writes the instances left, when its finishing stage came to its end,
    /// and how many were not watched. Everything before was looked at.
    pub(super) fn end(&mut self, module: &Module, look: Look<'_>, trace: &mut Tracing) {
        self.look(module, look, trace);
        if self.finished {
            for w in &self.watched {
                trace.refs(&RefChange {
                    object: &w.object,
                    class: w.class,
                    from: None,
                    to: w.count,
                    state: Some(RefState::Left),
                    place: None,
                    ending: true,
                });
            }
        }
        if self.skipped > 0 {
            trace.refs_skipped(self.skipped);
        }
    }

    fn compare(&mut self, module: &Module, look: Look<'_>, trace: &mut Tracing) {
        let heap = look.memory.heap;
        if let Some((r, old)) = self.making.take()
            && let Some(&h) = look.memory.regs.get(r)
            // The same when no instance could be made (a handle is never used again)
            && h != old
        {
            self.made.push(h);
        }
        let (now, ending) = (&self.now, self.ending);
        let mut place = None;
        let mut write = |w: &Watched, from, to, state| {
            let place = *place.get_or_insert_with(|| now.place(module, look.frames));
            trace.refs(&RefChange {
                object: &w.object,
                class: w.class,
                from,
                to,
                state,
                place,
                ending,
            });
        };
        self.watched
            .retain_mut(|w| match heap.obj_ref_count(w.handle) {
                Ok(n) => {
                    if let Some(last) = w.count
                        && last != n
                    {
                        w.count = Some(n);
                        w.dying |= n == 0;
                        write(w, Some(last), w.count, None);
                    }
                    true
                }
                Err(_) => {
                    // What frees an instance at once lets go of its last reference in the same step
                    let from = w.count.filter(|&n| n > 0 && !w.dying);
                    let to = if from.is_some() { Some(0) } else { w.count };
                    write(w, from, to, Some(RefState::Freed));
                    false
                }
            });
        for h in self.made.drain(..) {
            // An instance freed by the step that made it is not seen
            let Ok(class) = heap.obj_class(h) else {
                continue;
            };
            if !self.classes.get(class as usize).is_some_and(|&c| c) {
                continue;
            }
            // The exception of a `New` without memory may be in the register it was to fill
            if self.watched.iter().any(|w| w.handle == h) {
                continue;
            }
            if self.watched.len() == MAX_WATCHED {
                self.skipped += 1;
                continue;
            }
            let count = watched_count(heap, h);
            let w = Watched {
                handle: h,
                class,
                object: instance_name(heap, class, h),
                count,
                dying: false,
            };
            write(&w, count.map(|_| 0), count, Some(RefState::Created));
            self.watched.push(w);
        }
    }
}

/// The count of the instance `h`, or `None` if its class is managed by hand.
fn watched_count(heap: &Heap, h: Slot) -> Option<u32> {
    match heap.obj_counted(h) {
        Ok(true) => heap.obj_ref_count(h).ok(),
        _ => None,
    }
}

/// Whether `f` is the boundary frame of what the VM or an extension does for an instruction of
/// the frame below.
fn is_work(f: &Frame) -> bool {
    matches!(f.func, DTOR_FN | CALLBACK_FN)
}

impl Position {
    /// The function and the line shown for the last instruction (`user_place`): the frames below
    /// its own are still there.
    fn place(&self, module: &Module, frames: &[Frame]) -> Option<(u32, u32)> {
        let at = self.at?;
        let below = frames[..at.below.min(frames.len())].iter().rev();
        let below = below.map(|f| (f.func, frame_pos(f, false)));
        let mut own = visible_in(module, &[(at.func, at.pc)]);
        if at.leaving {
            own.truncate(1);
        }
        let shown = own.into_iter().rev();
        user_place(module, shown.chain(visible_outward(module, below)))
    }
}

#[cfg(test)]
mod tests {
    use super::super::probe::tests::AGAIN;
    use super::super::tests::compiled;
    use super::super::trace::tests::{Kept, finished_trace, only};
    use super::super::{ProbeTotals, TraceEvents, TraceOptions, VerifiedModule};
    use super::Arc;
    use crate::driver::test_options;

    fn refs_of(names: &[&str]) -> TraceOptions {
        TraceOptions {
            events: TraceEvents::NONE,
            refs: names.iter().map(|n| n.to_string()).collect(),
            ..TraceOptions::default()
        }
    }

    /// The trace of the program `src` to its end, without the times, the same with the calls
    /// inlined or not.
    fn refs(src: &str, options: TraceOptions) -> String {
        let trace = finished_trace(src, options, &AGAIN);
        let lines = trace.lines().map(|l| match l.split_once("ms  ") {
            Some((_, rest)) => format!("{rest}\n"),
            None => format!("{l}\n"),
        });
        lines.collect()
    }

    // Every change is told with the line that made it: also what a destructor's instance held,
    // which the line that destroyed the instance let go of, and what the program held to its end.
    #[test]
    fn changes_have_the_line_that_made_them() {
        let src = "program T;
type
  TBox = class(TRefObject)
    Next: TBox;
  end;
  TOwner = class(TRefObject)
    Box: TBox;
    destructor Destroy; override;
  end;
var
  Kept: TBox;
  N: Integer;
destructor TOwner.Destroy;
begin
  var Mine := Box;
  Inc(N);
end;
procedure Work;
begin
  var A := TBox.Create;
  var B := A;
  B := nil;
  Kept := A;
  var O := TOwner.Create;
  O.Box := TBox.Create;
  O := nil;
  Inc(N);
end;
begin
  Work;
  var C := TBox.Create;
  C.Next := C;
end.";
        let expected = "\
main  refs TBox@1 0 -> 1 created at T.Work (t.pas:20)
main  refs TBox@1 1 -> 2 at T.Work (t.pas:21)
main  refs TBox@1 2 -> 1 at T.Work (t.pas:22)
main  refs TBox@1 1 -> 2 at T.Work (t.pas:23)
main  refs TBox@3 0 -> 1 created at T.Work (t.pas:25)
main  refs TBox@3 1 -> 2 at T.Work (t.pas:25)
main  refs TBox@3 2 -> 3 at T.TOwner.Destroy (t.pas:15)
main  refs TBox@3 3 -> 2 at T.TOwner.Destroy (t.pas:17)
main  refs TBox@3 2 -> 1 at T.Work (t.pas:26)
main  refs TBox@1 2 -> 1 at T.Work (t.pas:28)
main  refs TBox@3 1 -> 0 freed at T.Work (t.pas:28)
main  refs TBox@3 0 -> 1 created at T.<main> (t.pas:31)
main  refs TBox@3 1 -> 2 at T.<main> (t.pas:32)
main  refs TBox@3 2 -> 1 at T.<main> (t.pas:33)
main  refs TBox@1 1 -> 0 freed at the end
main  refs TBox@3 1 left at the end
";
        assert_eq!(refs(src, refs_of(&["T.TBox"])), expected);
        // Its last reference goes before its destructor runs
        let expected = "\
main  refs TOwner@2 0 -> 1 created at T.Work (t.pas:24)
main  refs TOwner@2 1 -> 0 at T.Work (t.pas:26)
main  refs TOwner@2 0 freed at T.Work (t.pas:26)
";
        assert_eq!(refs(src, refs_of(&["T.TOwner"])), expected);
    }

    // An instance is found however it is made: through a class reference, by RTTI, by an extension,
    // by the VM (an exception). A descendant is of the class named; a class managed by hand has no
    // count.
    #[test]
    fn instances_are_found_however_they_are_made() {
        let src = "program T;
uses System.SysUtils, System.Rtti, Again;
type
  TBase = class(TRefObject)
    constructor Create; virtual;
  end;
  TBaseClass = class of TBase;
  TDerived = class(TBase)
  end;
  THand = class
  end;
constructor TBase.Create;
begin
end;
begin
  var C: TBaseClass := TDerived;
  var D := C.Create;
  D := nil;
  var Ctx := TRttiContext.Create;
  Ctx.GetType(TDerived).GetMethod('Create').Invoke(TDerived, []);
  var S := TSlow.Create;
  S := nil;
  var H := THand.Create;
  H.Free;
  var Zero := 0;
  try
    WriteLn(1 div Zero);
  except
    Inc(Zero);
  end;
end.";
        let options = refs_of(&["T.TBase", "Again.*", "T.THand", "System.EDivByZero"]);
        let expected = "\
main  refs TDerived@1 0 -> 1 created at T.<main> (t.pas:17)
main  refs TDerived@1 1 -> 0 freed at T.<main> (t.pas:18)
main  refs TDerived@15 0 -> 1 created at T.<main> (t.pas:20)
main  refs TDerived@15 1 -> 2 at T.<main> (t.pas:20)
main  refs TDerived@15 2 -> 1 at T.<main> (t.pas:20)
main  refs TSlow@21 0 -> 1 created at T.<main> (t.pas:21)
main  refs TSlow@21 1 -> 0 freed at T.<main> (t.pas:22)
main  refs THand@21 created at T.<main> (t.pas:23)
main  refs THand@21 freed at T.<main> (t.pas:24)
main  refs EDivByZero@22 0 -> 1 created at T.<main> (t.pas:27)
main  refs EDivByZero@22 1 -> 0 freed at T.<main> (t.pas:26)
main  refs TDerived@15 1 -> 0 freed at T.<main> (t.pas:31)
";
        assert_eq!(refs(src, options), expected);
    }

    // What the frames an exception leaves held is let go of where each was, in the calls left.
    #[test]
    fn exceptions_let_go_frame_by_frame() {
        let src = "program T;
uses System.SysUtils;
type
  TBox = class(TRefObject)
  end;
procedure Inner(const X: TBox);
begin
  var A := TBox.Create;
  raise EConvertError.Create('');
end;
procedure Outer;
begin
  var B := TBox.Create;
  Inner(B);
end;
begin
  try
    Outer;
  except
  end;
end.";
        let options = TraceOptions {
            refs: vec!["t.tbox".into()],
            ..only("calls")
        };
        let expected = "\
main  enter T.<main> (t.pas:18)
main    enter T.Outer (t.pas:13)
main      refs TBox@1 0 -> 1 created at T.Outer (t.pas:13)
main      enter T.Inner (t.pas:8)
main        refs TBox@2 0 -> 1 created at T.Inner (t.pas:8)
main      leave T.Inner 2.000ms (raised EConvertError)
main      refs TBox@2 1 -> 0 freed at T.Inner (t.pas:9)
main    leave T.Outer 6.000ms (raised EConvertError)
main    refs TBox@1 1 -> 0 freed at T.Outer (t.pas:14)
main  leave T.<main> 9.000ms
";
        assert_eq!(refs(src, options), expected);
    }

    // What the standard library does is told at the line that called it.
    #[test]
    fn library_changes_are_of_the_line_that_called_it() {
        let src = "program T;
uses System.Generics.Collections;
type
  TBox = class(TRefObject)
  end;
begin
  var B := TBox.Create;
  var L := TList<TBox>.Create;
  L.Add(B);
  L.Free;
  B := nil;
end.";
        let expected = "\
main  refs TBox@1 0 -> 1 created at T.<main> (t.pas:7)
main  refs TBox@1 1 -> 2 at T.<main> (t.pas:9)
main  refs TBox@1 2 -> 1 at T.<main> (t.pas:10)
main  refs TBox@1 1 -> 0 freed at T.<main> (t.pas:11)
";
        assert_eq!(refs(src, refs_of(&["T.TBox"])), expected);
    }

    // A callback of an extension is a routine of its own, and what the extension lets go of is of
    // the line that called it.
    #[test]
    fn callbacks_have_their_own_lines() {
        let src = "program T;
uses Again;
type
  TBox = class(TRefObject)
  end;
var
  B: TBox;
  N: Integer;
procedure Hold;
begin
  var Mine := B;
  Inc(N);
end;
begin
  B := TBox.Create;
  Twice(Hold);
  B := nil;
end.";
        let expected = "\
main  refs TBox@1 0 -> 1 created at T.<main> (t.pas:15)
main  refs TBox@1 1 -> 2 at T.<main> (t.pas:15)
main  refs TBox@1 2 -> 1 at T.<main> (t.pas:15)
main  refs TBox@1 1 -> 2 at T.Hold (t.pas:11)
main  refs TBox@1 2 -> 1 at T.Hold (t.pas:13)
main  refs TBox@1 1 -> 2 at T.Hold (t.pas:11)
main  refs TBox@1 2 -> 1 at T.Hold (t.pas:13)
main  refs TBox@1 1 -> 0 freed at T.<main> (t.pas:17)
";
        assert_eq!(refs(src, refs_of(&["T.TBox"])), expected);
    }

    // Each task goes on from where it was.
    #[test]
    fn tasks_have_their_own_lines() {
        let src = "program T;
uses Puy.Tasks;
type
  TBox = class(TRefObject)
  end;
var
  B: TBox;
  N: Integer;
procedure Work;
begin
  var Mine := B;
  TTask.Yield;
  Mine := nil;
  Inc(N);
end;
begin
  B := TBox.Create;
  var F := TTask.Future(Work);
  var G := TTask.Future(Work);
  F.Wait;
  G.Wait;
  B := nil;
end.";
        let expected = "\
main  refs TBox@1 0 -> 1 created at T.<main> (t.pas:17)
main  refs TBox@1 1 -> 2 at T.<main> (t.pas:17)
main  refs TBox@1 2 -> 1 at T.<main> (t.pas:17)
task 1  refs TBox@1 1 -> 2 at T.Work (t.pas:11)
task 2  refs TBox@1 2 -> 3 at T.Work (t.pas:11)
task 1  refs TBox@1 3 -> 2 at T.Work (t.pas:13)
task 2  refs TBox@1 2 -> 1 at T.Work (t.pas:13)
main  refs TBox@1 1 -> 0 freed at T.<main> (t.pas:22)
";
        assert_eq!(refs(src, refs_of(&["T.TBox"])), expected);
    }

    // An exception raised in an inlined call lets go of what the frame around it held at the line of
    // that call.
    #[test]
    fn inlined_calls_hold_nothing() {
        let src = "program T;
type
  TBox = class(TRefObject)
  end;
var N: Integer;
procedure Check(X: Integer);
begin
  N := 100 div X;
end;
procedure Outer;
begin
  var B := TBox.Create;
  Check(0);
end;
begin
  try
    Outer;
  except
  end;
end.";
        let expected = "\
main  refs TBox@1 0 -> 1 created at T.Outer (t.pas:12)
main  refs TBox@1 1 -> 0 freed at T.Outer (t.pas:13)
";
        assert_eq!(refs(src, refs_of(&["T.TBox"])), expected);
    }

    // The exception a handler was at is let go of by the frame of the handler, which another
    // exception leaves.
    #[test]
    fn handled_exceptions_are_of_the_handler() {
        let src = "program T;
uses System.SysUtils;
type
  EFirst = class(Exception)
  end;
procedure Inner;
begin
  raise Exception.Create('');
end;
procedure Outer;
begin
  try
    raise EFirst.Create('');
  except
    Inner;
  end;
end;
begin
  try
    Outer;
  except
  end;
end.";
        let expected = "\
main  refs EFirst@1 0 -> 1 created at T.Outer (t.pas:13)
main  refs EFirst@1 1 -> 0 freed at T.Outer (t.pas:15)
";
        assert_eq!(refs(src, refs_of(&["T.EFirst"])), expected);
    }

    // What a destructor and a callback held is let go of in them, also when `Halt` ends them.
    #[test]
    fn halt_in_a_destructor_and_a_callback() {
        let program = |body: &str| {
            format!(
                "program T;
uses Again;
type
  TBox = class(TRefObject)
  end;
  TOwner = class(TRefObject)
    destructor Destroy; override;
  end;
destructor TOwner.Destroy;
begin
  var A := TBox.Create;
  Halt(0);
end;
procedure Hold;
begin
  var B := TBox.Create;
  Halt(0);
end;
begin
  {body}
end."
            )
        };
        let expected = "\
main  refs TBox@2 0 -> 1 created at T.TOwner.Destroy (t.pas:11)
main  refs TBox@2 1 -> 0 freed at T.TOwner.Destroy (t.pas:12)
";
        let destroy = program("TOwner.Create;");
        assert_eq!(refs(&destroy, refs_of(&["T.TBox"])), expected);
        let expected = "\
main  refs TBox@2 0 -> 1 created at T.Hold (t.pas:16)
main  refs TBox@2 1 -> 0 freed at T.Hold (t.pas:17)
";
        let callback = program("Twice(Hold);");
        assert_eq!(refs(&callback, refs_of(&["T.TBox"])), expected);
    }

    // What the frames `Halt` drops held is let go of where each was.
    #[test]
    fn halt_lets_go_frame_by_frame() {
        let src = "program T;
type
  TBox = class(TRefObject)
  end;
procedure Work;
begin
  var A := TBox.Create;
  Halt(0);
end;
begin
  var B := TBox.Create;
  Work;
end.";
        let expected = "\
main  refs TBox@1 0 -> 1 created at T.<main> (t.pas:11)
main  refs TBox@2 0 -> 1 created at T.Work (t.pas:7)
main  refs TBox@2 1 -> 0 freed at T.Work (t.pas:8)
main  refs TBox@1 1 -> 0 freed at T.<main> (t.pas:12)
";
        assert_eq!(refs(src, refs_of(&["T.TBox"])), expected);
    }

    // The table has so many instances at a time: those past it are counted, and one freed makes room.
    #[test]
    fn instances_past_the_table_are_counted() {
        let src = "program T;
type
  TBox = class(TRefObject)
  end;
var A: TArray<TBox>;
begin
  SetLength(A, 70);
  for var I := 0 to 69 do
    A[I] := TBox.Create;
  A := nil;
  var B := TBox.Create;
end.";
        let trace = refs(src, refs_of(&["T.TBox"]));
        let count = |state: &str| trace.lines().filter(|l| l.contains(state)).count();
        assert_eq!((count(" created at "), count(" freed at ")), (65, 65));
        let last = "main  refs 6 more instances were not watched (64 at a time)";
        assert_eq!(trace.lines().last(), Some(last));
    }

    // As JSON each part is a field of its own, with the full name of the class.
    #[test]
    fn json_records() {
        let src = "program T;
type
  TBox = class(TRefObject)
  end;
  THand = class
  end;
var B: TBox;
begin
  B := TBox.Create;
  THand.Create;
end.";
        let options = TraceOptions {
            json: true,
            ..refs_of(&["T.*"])
        };
        let trace = finished_trace(src, options, &AGAIN);
        let expected = r#"{"schema":"puy.trace/1","time_ms":1.000,"event":"refs","isolate":0,"task":0,"object":"TBox@1","class":"T.TBox","from":0,"to":1,"state":"created","function":"T.<main>","file":"t.pas","line":9}
{"schema":"puy.trace/1","time_ms":2.000,"event":"refs","isolate":0,"task":0,"object":"TBox@1","class":"T.TBox","from":1,"to":2,"function":"T.<main>","file":"t.pas","line":9}
{"schema":"puy.trace/1","time_ms":3.000,"event":"refs","isolate":0,"task":0,"object":"TBox@1","class":"T.TBox","from":2,"to":1,"function":"T.<main>","file":"t.pas","line":9}
{"schema":"puy.trace/1","time_ms":4.000,"event":"refs","isolate":0,"task":0,"object":"THand@2","class":"T.THand","state":"created","function":"T.<main>","file":"t.pas","line":10}
{"schema":"puy.trace/1","time_ms":5.000,"event":"refs","isolate":0,"task":0,"object":"TBox@1","class":"T.TBox","from":1,"to":0,"state":"freed"}
{"schema":"puy.trace/1","time_ms":6.000,"event":"refs","isolate":0,"task":0,"object":"THand@2","class":"T.THand","state":"left"}
"#;
        assert_eq!(trace, expected);
    }

    // The trace stops at its limit here too, and the rest runs in the plain loop.
    #[test]
    fn limit_stops_the_changes() {
        let src = "program T;
type
  TBox = class(TRefObject)
  end;
begin
  for var I := 1 to 100 do
  begin
    var B := TBox.Create;
    B := nil;
  end;
end.";
        let options = TraceOptions {
            limit: 2,
            ..refs_of(&["T.TBox"])
        };
        let expected = "\
main  refs TBox@1 0 -> 1 created at T.<main> (t.pas:8)
main  refs TBox@1 1 -> 0 freed at T.<main> (t.pas:9)
the trace stops after 2 records (`--trace-limit`)
";
        assert_eq!(refs(src, options), expected);
    }

    // A name is of classes only, and one no class is of is told.
    #[test]
    fn unmatched_classes_are_told() {
        let src = "program T;
type
  TBox = class(TRefObject)
  end;
begin
  TBox.Create;
end.";
        let module = compiled(src, &test_options(), &[]);
        let module = VerifiedModule::new(module).expect("verified");
        let options = refs_of(&["T.tbox", "TBox", "T.<main>", "*.TBox", "System.TObject"]);
        let totals = ProbeTotals::trace(&module, options, Arc::new(Kept::default()));
        assert_eq!(totals.unmatched_trace_classes(), ["TBox", "T.<main>"]);
        assert_eq!(totals.unmatched_trace_names(), [""; 0]);
    }
}
