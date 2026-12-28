//! IR: typed virtual registers and basic blocks (`docs/design/compiler-pipeline.md` 3.5,
//! `docs/design/lifetime.md` 3.10).
//!
//! `lower` builds the IR from the HIR, `codegen` turns it into bytecode, and `dump_ir` prints it
//! (`puy check --dump ir`; `docs/spec/bytecode.md` 5.1). Instruction names are the bytecode names:
//! an instruction maps to one bytecode instruction except for calls (whose arguments codegen lays out)
//! and the block terminators (whose fall-through jumps codegen drops).

mod devirt;
mod dump;
mod expand;
pub mod inline;
pub mod lower;
pub mod opt;
pub mod reach;
pub mod rtti;

pub use dump::dump_ir;

use crate::bytecode::HostEntry;
use crate::sema::hir::VarKind;
use crate::sema::types::{Const, Ty, TypeTable};
use crate::source::TextRange;

/// Whether a value fits the immediate of `LoadInt` (`docs/spec/bytecode.md` 1.2): otherwise it is
/// loaded from the constant pool with `LoadConst`.
pub fn fits_load_int(v: i64) -> bool {
    (i64::from(i16::MIN)..=i64::from(i16::MAX)).contains(&v)
}

/// A virtual register.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Reg {
    /// A named variable (`vN`; the number is the HIR `VarId`).
    Var(u32),
    /// A temporary created by `lower` (`tN`; an index into `Function::temps`).
    Temp(u32),
    /// The static link of a nested routine (`link`; the hidden first argument, register 0;
    /// `docs/spec/semantics.md` 4.9).
    Link,
}

/// What a temporary holds (the kind column of `.reg tN`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TempKind {
    /// The value of an expression (`temp`).
    Value,
    /// A variable of an inlined routine (`inlined`; `inline`): as [`TempKind::Value`],
    /// but only the inlined copy (and the caller's code computing an argument) names it, so no
    /// handler of the caller reads it. `lower` makes none, so no dump shows it.
    Inlined,
    /// A reference slot made for a `var` / `out` argument (`ref`).
    Ref,
    /// The value of a field or element lent to a call (`lent`; `Lend`, `docs/design/lifetime.md`
    /// 3.7). It is not released with the frame even when managed: `Unlend` and the unwinding give
    /// it back.
    Lent,
    /// The state register of a `try..finally` (`state`; `docs/spec/exceptions.md` 6.3). An integer
    /// with a register of its own; the [`TempKind::Exception`] temporary created right after it
    /// gets the next register.
    State,
    /// The exception held by an `except` block, or propagated through a `finally` block
    /// (`exception`). It owns its value.
    Exception,
}

#[derive(Debug, Clone)]
pub struct Temp {
    /// `None` for reference slots and for the destination of a procedure call (`-` in the dump).
    pub ty: Option<Ty>,
    pub kind: TempKind,
    /// Where codegen puts the temporary (not shown in the dump).
    ///
    /// `Some(depth)`: the depth in the stack of temporaries when it was created. Codegen gives the
    /// temporary the register after the named variables and the owning temporaries plus this depth,
    /// so these temporaries are reused like a stack (the M1 rule). Call arguments and frames live here,
    /// at the top of the frame, so that a call only overwrites them. A managed value in such a
    /// temporary is owned by nobody: it is borrowed (a value or `const` argument;
    /// `docs/design/lifetime.md` 3.3).
    ///
    /// `None`: a register of its own that holds one reference of a managed value and is released at
    /// the end of the routine (one register per expression position; `docs/design/lifetime.md` 3.4).
    /// It is listed in [`Function::finally`].
    pub slot: Option<u32>,
}

/// A named variable (the `.reg vN` lines; the same numbering and kinds as `.var` in the `hir` dump).
#[derive(Debug, Clone)]
pub struct VarReg {
    /// Empty for hidden variables.
    pub name: String,
    pub ty: Ty,
    pub kind: VarKind,
    pub is_for_var: bool,
    /// Used by a nested routine or captured by an anonymous method: code the routine calls may
    /// read or write it (`docs/spec/semantics.md` 4.9, `docs/spec/objects.md` 9.6).
    pub shared: bool,
    /// A local record expanded into one register per field, or one of those registers
    /// (`docs/design/records.md` 3.9).
    pub expand: VarExpand,
    /// Where the variable can be seen (without the end), when that is not the whole routine: an
    /// inline variable, `E` of `on E`. Only under [`Module::variable_dump`]; empty when its
    /// declaration was not lowered.
    pub scope: Option<(Position, Position)>,
}

/// A place between the instructions of a function, in layout order: before the instruction
/// `inst` of the block `block`, or before its terminator past the last instruction.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub struct Position {
    pub block: BlockId,
    pub inst: u32,
}

/// Whether a named variable takes part in the expansion of a local record
/// (`docs/design/records.md` 3.9; the `ir` dump, `docs/spec/bytecode.md` 5.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VarExpand {
    No,
    /// The record: its fields are the variables `first..first + count` (in the order of its flat
    /// layout), and its own register is not used.
    Whole {
        first: u32,
        count: u32,
    },
    /// The register of a field of the expanded record `of`.
    Field {
        of: u32,
    },
}

/// An operand of a plain instruction.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Operand {
    Reg(Reg),
    /// An immediate (`LoadInt` value, `AddIntI` delta, the width of `Narrow` and `StrToIntIO`).
    Imm(i64),
    /// An integer constant (codegen puts it in the constant pool).
    Int(i64),
    /// A floating-point constant as the bits of an `f64` (codegen puts it in the constant pool).
    Float(u64),
    /// A string constant in UTF-16 code units (codegen puts it in the constant pool).
    Str(Vec<u16>),
    /// A `UTF8String` constant (codegen puts it in the constant pool as kind 7).
    U8(String),
    Global(u32),
    Func(u32),
    /// A function index plus `add` as an integer value (`LoadInt` / `LoadConst`; a routine value
    /// or a closure's function, `docs/spec/objects.md` 14.9). Codegen notes where it is, to
    /// renumber it when instantiations are shared (`docs/spec/generics.md` 7).
    FuncValue {
        func: u32,
        add: i64,
    },
    Host(u32),
    /// An extension function (`CallExt`; an index of `Module::exts`).
    Ext(u32),
    /// The entry `index` of the receiver's class's virtual method table (`CallVirtual`); `name`
    /// is the full name of the method the static type names (for the dump).
    Virtual {
        index: u32,
        name: String,
    },
    /// An interface call target (`CallIntf`; `docs/spec/objects.md` 14.7): the interface and the
    /// method number (codegen puts them in the interface call target section); `name` is the
    /// method's full name (for the dump).
    Intf {
        intf: Ty,
        method: u32,
        name: String,
    },
    /// A record or static array type (`Unique`; codegen puts it in the type section).
    Type(Ty),
    /// A class as the value of a class reference (`LoadInt`; `docs/spec/objects.md` 14.1): its
    /// type index + 1.
    ClassRef(Ty),
    /// The type information number of a type (`LoadInt`, `TypeInfo(T)`; `docs/spec/rtti.md`
    /// 2.2, 7.1): codegen numbers the entries of the type information section.
    TypeInfo(Ty),
    /// The debug type number of a type (`LoadInt` before `AssertValue`;
    /// `docs/spec/semantics.md` 5.4): codegen puts its entry in the debug information section.
    DebugType(Ty),
    /// A record or static array constant (codegen puts it and its elements in the constant pool).
    Agg(Ty, Const),
    /// A `resourcestring` (`ResStr`; `docs/spec/semantics.md` 3.6): its full name and original
    /// text (codegen puts it in the resource string section, and the text in the constant pool).
    ResStr {
        name: String,
        text: Vec<u16>,
    },
}

#[derive(Debug, Clone)]
pub enum InstKind {
    /// Operands in the order of the bytecode instruction's fields. A consecutive register range
    /// (`StrCopy`, `StrPos`, `StrToIntDef`) lists each register of the range.
    Plain(Vec<Operand>),
    /// `Call` / `CallHost` / `CallMethod` / `CallVirtual`. `callee` is `Operand::Func`,
    /// `Operand::Host` or `Operand::Virtual`.
    Call {
        dst: Option<Reg>,
        callee: Operand,
        args: Vec<Reg>,
        /// Where the callee's frame starts: the arguments are in it and the following temporaries,
        /// and the result comes back in it. The first argument, or a temporary of its own when there are none.
        frame: Reg,
    },
}

#[derive(Debug, Clone)]
pub struct Inst {
    pub op: u16,
    pub kind: InstKind,
    pub line: u32,
}

/// Calls `$each` with a reference to every register operand of the instruction kind `$kind`
/// (`&InstKind` or `&mut InstKind`; the one walk for [`Inst::each_reg`] and
/// [`Inst::each_reg_mut`]).
macro_rules! inst_kind_regs {
    ($kind:expr, $each:expr) => {
        match $kind {
            InstKind::Plain(ops) => {
                for o in ops {
                    if let Operand::Reg(r) = o {
                        $each(r);
                    }
                }
            }
            InstKind::Call {
                dst,
                callee,
                args,
                frame,
            } => {
                if let Some(d) = dst {
                    $each(d);
                }
                if let Operand::Reg(r) = callee {
                    $each(r);
                }
                for a in args {
                    $each(a);
                }
                $each(frame);
            }
        }
    };
}

/// Calls `$each` with a reference to every register the terminator `$term` reads (`&Term` or
/// `&mut Term`; the one walk for [`Term::each_reg`] and [`Term::each_reg_mut`]).
macro_rules! term_regs {
    ($term:expr, $each:expr) => {
        match $term {
            Term::Jmp(_) | Term::RetVoid => {}
            Term::Branch { a, b, .. } => {
                $each(a);
                if let Some(b) = b {
                    $each(b);
                }
            }
            Term::BranchImm { a, .. } => $each(a),
            Term::ForLoop { counter, limit, .. } => {
                $each(counter);
                $each(limit);
            }
            Term::Ret(r) | Term::Halt(r) | Term::Raise(r) => $each(r),
            Term::RaiseOuter(a, b) => {
                $each(a);
                $each(b);
            }
            Term::EndFinally { state, .. } => $each(state),
        }
    };
}

/// Calls `$each` with every block a terminator may go to (by reference, shared or mutable as
/// `$term` is).
macro_rules! term_targets {
    ($term:expr, $each:expr) => {
        match $term {
            Term::Jmp(t) => $each(t),
            Term::Branch { then, other, .. } | Term::BranchImm { then, other, .. } => {
                $each(then);
                $each(other);
            }
            Term::ForLoop { top, exit, .. } => {
                $each(top);
                $each(exit);
            }
            Term::EndFinally { next, targets, .. } => {
                $each(next);
                for t in targets {
                    $each(t);
                }
            }
            Term::Ret(_)
            | Term::RetVoid
            | Term::Halt(_)
            | Term::Raise(_)
            | Term::RaiseOuter(..) => {}
        }
    };
}

impl Inst {
    /// Calls `each` with every register operand.
    pub fn each_reg(&self, mut each: impl FnMut(Reg)) {
        let mut each = |r: &Reg| each(*r);
        inst_kind_regs!(&self.kind, each);
    }

    /// Calls `each` with every register operand, which it may change.
    pub fn each_reg_mut(&mut self, mut each: impl FnMut(&mut Reg)) {
        inst_kind_regs!(&mut self.kind, each);
    }
}

/// Index of a block in `Function::blocks` (`bbN`; the order codegen lays the blocks out in).
pub type BlockId = u32;

/// The instruction that ends a block.
#[derive(Debug, Clone)]
pub enum Term {
    Jmp(BlockId),
    /// `JmpIfTrue` / `JmpIfFalse` (`b` is `None`) and the compare-and-branch instructions.
    /// Goes to `then` when the condition holds and to `other` when it does not.
    Branch {
        op: u16,
        a: Reg,
        b: Option<Reg>,
        then: BlockId,
        other: BlockId,
    },
    /// A compare-and-branch with an immediate (`JmpIfEqIntI` and the others; made by
    /// [`opt`] from a constant loaded into a temporary).
    BranchImm {
        op: u16,
        a: Reg,
        imm: i64,
        then: BlockId,
        other: BlockId,
    },
    /// The end of a `for` loop's iteration (`ForLoopUp` / `ForLoopDown`; made by [`opt`] from
    /// `JmpIfEqInt counter, limit` and a block of `AddIntI counter, counter, delta` jumping back):
    /// unless `counter` equals `limit`, it steps by `delta` and goes to `top`, else to `exit`.
    ForLoop {
        counter: Reg,
        limit: Reg,
        delta: i64,
        top: BlockId,
        exit: BlockId,
    },
    Ret(Reg),
    RetVoid,
    Halt(Reg),
    /// `Raise`: raises the exception in the register (`docs/spec/exceptions.md` 6.2).
    Raise(Reg),
    /// `RaiseOuter A B`: raises `A` with `B` as its `InnerException`.
    RaiseOuter(Reg, Reg),
    /// `EndFinally` (`docs/spec/exceptions.md` 6.2): the end of a `finally` block. State 0 goes on
    /// to `next`; state `k + 2` goes to `targets[k - 1]` (codegen puts a `Jmp` to each after the
    /// instruction).
    EndFinally {
        state: Reg,
        next: BlockId,
        targets: Vec<BlockId>,
    },
}

impl Term {
    /// Calls `each` with every register the terminator reads.
    pub fn each_reg(&self, mut each: impl FnMut(Reg)) {
        let mut each = |r: &Reg| each(*r);
        term_regs!(self, each);
    }

    /// Calls `each` with every register the terminator reads, which it may change.
    pub fn each_reg_mut(&mut self, mut each: impl FnMut(&mut Reg)) {
        term_regs!(self, each);
    }

    /// Calls `each` with every block the terminator may go to.
    pub fn each_target(&self, mut each: impl FnMut(BlockId)) {
        let mut each = |t: &BlockId| each(*t);
        term_targets!(self, each);
    }

    /// Calls `each` with every block the terminator may go to, which it may change.
    pub fn each_target_mut(&mut self, mut each: impl FnMut(&mut BlockId)) {
        term_targets!(self, each);
    }
}

/// An entry of the handler table (`docs/spec/exceptions.md` 6.3), with inclusive block ranges in
/// layout order.
#[derive(Debug, Clone)]
pub struct TryEntry {
    pub finally: bool,
    pub body: (BlockId, BlockId),
    /// The `except` block (with the dispatch of the handlers), or the `finally` block (its last
    /// block ends with `EndFinally`).
    pub handler: (BlockId, BlockId),
    /// `except`: the exception. `finally`: the state; the exception is the next temporary.
    pub reg: Reg,
    /// `finally`: the exception being propagated.
    pub exc: Option<Reg>,
    /// `except`: the `on` clauses in order, the `else` part last.
    pub clauses: Vec<Clause>,
}

/// An `on` clause of a `try..except` ([`TryEntry::clauses`]).
#[derive(Debug, Clone, Copy)]
pub struct Clause {
    /// The class (`None`: every exception).
    pub class: Option<Ty>,
    pub then: crate::bytecode::vars::Then,
}

#[derive(Debug, Clone)]
pub struct Block {
    pub insts: Vec<Inst>,
    pub term: Term,
    pub term_line: u32,
}

#[derive(Debug, Clone)]
pub struct Function {
    /// Fully qualified name (`Hello.Greet`).
    pub name: String,
    /// The source file: the index of a unit in `Module::units`, or past them, of a path in
    /// `Module::included` (`bytecode.md` 3.2).
    pub file: u32,
    /// For a routine of an instantiation, where it comes from: codegen shares the functions of
    /// the same generic routine that come out the same (`docs/spec/generics.md` 7).
    pub origin: Option<crate::sema::hir::GenericOrigin>,
    /// Short name (for diagnostics).
    pub short_name: String,
    /// Position of the name in the heading (for diagnostics).
    pub name_span: TextRange,
    /// The number of arguments, the static link included.
    pub params: u32,
    /// Takes the static link (`Reg::Link`) as its first argument; the named variables follow it.
    pub link: bool,
    /// The function whose frame the static link points to: the one the routine is nested in
    /// (`docs/spec/semantics.md` 4.9). Set when `link` is.
    pub outer: Option<u32>,
    pub vars: Vec<VarReg>,
    pub temps: Vec<Temp>,
    /// `bb0` is the entry.
    pub blocks: Vec<Block>,
    /// Registers released by the implicit `finally` when the routine ends, in release order
    /// (`docs/design/lifetime.md` 3.8): managed value parameters, `Result` and locals in declaration
    /// order, then the owning temporaries in creation order.
    pub finally: Vec<Reg>,
    /// The handler table, inner entries first.
    pub tries: Vec<TryEntry>,
    /// A constructor or a destructor: never inlined (`docs/design/inlining.md` 3.3).
    pub lifecycle: bool,
    /// Of a unit measured for coverage (`docs/spec/test.md` 16): it holds the markers of its
    /// statements (`Nop`), and codegen neither inlines (it or into it) nor optimizes it.
    pub measured: bool,
    /// The types of the values the function makes a `TValue` of (`ValueWrap`), the instances'
    /// static types: what [`reach`] tells the values a log can be given from.
    pub wraps: Vec<Ty>,
    /// The calls inlined into the function ([`inline`]; empty in what `lower` makes), outer
    /// entries before the entries inside them.
    pub inlines: Vec<InlineSite>,
}

/// A call inlined into a function (`docs/design/inlining.md` 3.6): the blocks that stand for the
/// callee's body.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InlineSite {
    /// The first and last block of the body, in layout order.
    pub blocks: (BlockId, BlockId),
    /// The function inlined.
    pub callee: u32,
    /// The line of the call.
    pub line: u32,
    /// The site the call is in (an index into `Function::inlines`), if the call was inlined into
    /// the callee of another site.
    pub outer: Option<u32>,
}

impl Function {
    /// The type of a register's value (`None` for the static link, reference slots and the
    /// destination of a procedure call).
    pub fn reg_type(&self, r: Reg) -> Option<Ty> {
        match r {
            // A cell's register holds the cell, a heap reference (`docs/spec/objects.md` 14.9)
            Reg::Var(v) => self
                .vars
                .get(v as usize)
                .filter(|v| !matches!(v.kind, VarKind::Cell { .. }))
                .map(|v| v.ty),
            Reg::Temp(t) => self.temps.get(t as usize).and_then(|t| t.ty),
            Reg::Link => None,
        }
    }
}

/// An extension function (`docs/spec/bytecode.md` 3.2, section 10): codegen gives the class its
/// type index.
#[derive(Debug, Clone)]
pub struct ExtFn {
    pub name: String,
    pub unit: u32,
    pub params: Vec<u8>,
    pub ret: u8,
    /// The extension class of an object result, the dynamic array type of a `TBytes` one.
    pub ret_type: Option<Ty>,
    pub ret_range: (i64, i64),
    pub sigs: Vec<crate::bytecode::ExtSig>,
    /// The shapes of the record and dynamic array arguments, then of the result
    /// ([`crate::bytecode::ExtEntry::shapes`]).
    pub shapes: Vec<crate::sema::native::NativeShape>,
}

/// An extension unit (`docs/spec/bytecode.md` 3.2, section 11).
#[derive(Debug, Clone)]
pub struct ExtUnit {
    pub name: String,
    pub fingerprint: u64,
    /// The extension classes: (the declared name, the class).
    pub classes: Vec<(String, Ty)>,
    /// The exception classes the unit declares: put in the type section, so that the VM finds
    /// the class an extension raises by name.
    pub exceptions: Vec<Ty>,
}

#[derive(Debug, Clone)]
pub struct Global {
    pub name: String,
    pub ty: Ty,
    /// `System.ExitCode` (`bytecode::GLOBAL_EXIT_CODE`).
    pub exit_code: bool,
    /// A `class var`: dropped when no kept function uses it (`reach::drop_unreachable`).
    pub class_var: bool,
}

/// The IR of a module.
#[derive(Debug, Clone)]
pub struct Module {
    /// Program name.
    pub program: String,
    /// Records and static arrays (names for the dump, slots for the type section).
    pub types: TypeTable,
    pub globals: Vec<Global>,
    pub hosts: Vec<HostEntry>,
    /// The extension functions the module calls (`CallExt`; `docs/spec/extensions.md` 4).
    pub exts: Vec<ExtFn>,
    /// The extension units of the program.
    pub ext_units: Vec<ExtUnit>,
    /// The exception classes of the standard library the VM raises
    /// (`bytecode::STDLIB_EXCEPTIONS`) declared by the program's units: put in the type section
    /// whether used or not, so that the VM finds them by name.
    pub raised: Vec<Ty>,
    /// In function table order (`bytecode.md` 3.2, `units.md` 6.1).
    pub funcs: Vec<Function>,
    /// The units in initialization order, the program last (`units.md` 6.3).
    pub units: Vec<UnitEntry>,
    /// The paths of the source files after the units' (`bytecode.md` 3.2): the files of a unit
    /// of the standard library joined from several files (`collections.md` 1.2).
    pub included: Vec<String>,
    /// Index of `<main>` in `funcs`.
    pub entry: u32,
    /// The function index of each HIR routine (the entries of the virtual method tables;
    /// `docs/spec/objects.md` 14.1). An abstract method has none (its entry is unused).
    pub func_index: Vec<u32>,
    /// The line of the name of each of `funcs`.
    pub name_lines: Vec<u32>,
    /// The test table of a test unit's module (`docs/spec/bytecode.md` 3.2, section 13): empty
    /// for any other module.
    pub tests: Vec<crate::bytecode::TestEntry>,
    /// The types with type information (`docs/spec/rtti.md` chapter 1), in the order they were
    /// found; empty when the module has no type information section (1.6). Set by
    /// `reach::drop_unreachable`.
    pub rtti: Vec<RttiType>,
    /// Compiled for showing the variables of the frames in the report of an uncaught exception
    /// (`docs/spec/exceptions.md` 7.3): every variable keeps its value in its register, so
    /// codegen neither inlines nor optimizes, and it writes the variable information section.
    pub variable_dump: bool,
}

/// A type of the type information section (`docs/spec/rtti.md` 1.1, 7.2) and, at the member
/// stage, its members.
#[derive(Debug, Clone)]
pub struct RttiType {
    pub ty: Ty,
    /// The member stage (the lists below are empty otherwise).
    pub members: bool,
    pub fields: Vec<RttiField>,
    pub props: Vec<RttiProp>,
    pub methods: Vec<RttiMethod>,
    /// The attributes written on the type.
    pub attrs: Vec<RttiAttr>,
    /// Put in the type section although the code does not use it otherwise (a dynamic array or
    /// big set whose values `ValueMake` makes; `docs/spec/rtti.md` 7.6).
    pub in_types: bool,
    /// The typed conversion through RTTI is reached (`ValueMake`): the flags it reads are
    /// written (`docs/spec/rtti.md` 7.6).
    pub serial: bool,
    /// The function of the type's values (`docs/spec/rtti.md` 7.6), when the typed conversion
    /// through RTTI is reached: whether one is the default value (a record or static array), its
    /// elements as an array (a container).
    pub value_func: Option<u32>,
}

/// An attribute: its class, and the function making its instance (`docs/spec/rtti.md` 7.4;
/// `None` when no API returning the attributes is reached).
#[derive(Debug, Clone)]
pub struct RttiAttr {
    pub class: Ty,
    pub make: Option<u32>,
}

/// A field of a type of the type information section: its first slot and width in the record or
/// instance (`docs/design/records.md`).
#[derive(Debug, Clone)]
pub struct RttiField {
    pub name: String,
    pub ty: Ty,
    pub vis: u8,
    pub pos: u32,
    pub width: u32,
    pub attrs: Vec<RttiAttr>,
}

/// What a property's accessor or a method's entry calls or reads (`docs/spec/bytecode.md` 3.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RttiCall {
    /// Nothing reached calls it (`docs/spec/rtti.md` 1.5), or there is nothing to call.
    None,
    /// A field: its first slot and width.
    Field(u32, u32),
    /// A function (its index in `Module::funcs`).
    Func(u32),
    /// The entry of the virtual method table of the instance's or class reference's class.
    Virtual(u32),
}

/// A property: the flags of its declared accessors, and what each reads or writes with the
/// bridge calling a method (`docs/spec/rtti.md` 7.3).
#[derive(Debug, Clone)]
pub struct RttiProp {
    pub name: String,
    pub ty: Ty,
    pub vis: u8,
    pub flags: u8,
    pub read: (RttiCall, Option<u32>),
    pub write: (RttiCall, Option<u32>),
    pub attrs: Vec<RttiAttr>,
}

/// A method: its `TMethodKind`, flags (static, virtual), parameters and result, what `Invoke`
/// calls and its bridge.
#[derive(Debug, Clone)]
pub struct RttiMethod {
    pub name: String,
    pub kind: u8,
    pub vis: u8,
    pub flags: u8,
    pub params: Vec<RttiParam>,
    pub ret: Option<Ty>,
    pub call: RttiCall,
    pub bridge: Option<u32>,
    pub attrs: Vec<RttiAttr>,
}

/// A parameter of a method or of a procedural type: its `TParamFlags`.
#[derive(Debug, Clone)]
pub struct RttiParam {
    pub name: String,
    pub ty: Ty,
    pub flags: u8,
    pub attrs: Vec<RttiAttr>,
}

/// A unit of the module.
#[derive(Debug, Clone)]
pub struct UnitEntry {
    pub name: String,
    /// The source path (`bytecode.md` 3.2).
    pub path: String,
    /// Index of its `<init>` in `funcs`.
    pub init: Option<u32>,
    /// Index of its `<fini>` in `funcs`.
    pub fini: Option<u32>,
    /// The unit's global variables (`units.md` 6.3).
    pub first_global: u32,
    pub global_count: u32,
}
