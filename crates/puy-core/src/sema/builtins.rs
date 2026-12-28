//! Tables of the built-ins in `System` and `System.SysUtils` (`docs/spec/semantics.md` chapters 5 and 8).

use super::hir::Builtin;
use super::types::{TCLASS, Ty, TypeId};
use crate::diagnostics::Code;

/// Built-in procedures (used as statements).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BuiltinProc {
    Write,
    WriteLn,
    ReadLn,
    /// `Read` (`docs/spec/semantics.md` 6.2).
    Read,
    /// `Flush(Output)` / `Flush(ErrOutput)` (`docs/spec/semantics.md` 6.1).
    Flush,
    Inc,
    Dec,
    Assert,
    Halt,
    Exit,
    Break,
    Continue,
    /// `SetLength` (`docs/spec/types.md` 2.3, chapter 7).
    SetLength,
    /// `Include` / `Exclude` (`docs/spec/types.md` 8.3).
    Include,
    Exclude,
    /// `Insert` / `Delete` of a string or a dynamic array (`docs/spec/semantics.md` 5.3,
    /// `docs/spec/types.md` 8.6).
    Insert,
    Delete,
    /// `Exchange` of two array elements (`docs/spec/types.md` chapter 7).
    Exchange,
    /// `FreeAndNil` of `System.SysUtils` (`docs/spec/objects.md` 3.2).
    FreeAndNil,
    /// `ArrayMoveRange(var A, FromIndex, ToIndex, Count)`: rotates a range of a dynamic array in
    /// place. Seen only from the units of the standard library (`docs/spec/collections.md` 12.1).
    ArrayMoveRange,
    /// `FreeIfClass(X)`: `X.Free` when the type of `X` is a class, nothing otherwise. Seen only
    /// from the units of the standard library (`docs/spec/collections.md` 12.1).
    FreeIfClass,
    /// `CheckDefaultOrder(X)`: `EInvalidOperation` when the type of `X` has no default order,
    /// nothing otherwise. Seen only from the units of the standard library
    /// (`docs/spec/collections.md` 10.2, 12.1).
    CheckDefaultOrder,
    /// `CheckClassType(X, What)`: `EInvalidOperation` (`What`, then `, but `…` is not a class`)
    /// when the type of `X` is not a class, nothing otherwise. Seen only from the units of the
    /// standard library (`docs/spec/collections.md` 9.3, 12.1).
    CheckClassType,
    /// `HashRelink(var Buckets, const Hashes, var Next, Count)`: makes the chains of a hash table
    /// again (`I95`). Seen only from the units of the standard library
    /// (`docs/spec/bytecode.md` 2.23).
    HashRelink,
    /// `ArraySortRange(var A, Index, Count)`: sorts a range of a dynamic array in place by the
    /// default order of its elements (`I96`). Seen only from the units of the standard library
    /// (`docs/spec/bytecode.md` 2.22).
    ArraySortRange,
    /// `ArrayCopyRange(var Dst, DstIndex, const Src, SrcIndex, Count)`: copies a range of an open
    /// array into another in place (`I219`). Seen only from the units of the standard library
    /// (`docs/spec/bytecode.md` 2.22).
    ArrayCopyRange,
    /// `ArrayFillRange(var A, Index, Count, const Value)`: sets the elements of a range of an open
    /// array to one value in place (`I220`). Seen only from the units of the standard library
    /// (`docs/spec/bytecode.md` 2.22).
    ArrayFillRange,
    /// Enables leak counting at isolate shutdown. Seen only from standard library units.
    RequestLeakReport,
    /// `Randomize` (requirements §8.9).
    Randomize,
}

/// The special variables `Input`, `Output` and `ErrOutput` of `System` (`docs/spec/semantics.md`
/// 6.1). They are only allowed as the first argument of the standard I/O routines (E0740).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StdFile {
    Input,
    Output,
    ErrOutput,
}

impl StdFile {
    pub fn name(self) -> &'static str {
        match self {
            StdFile::Input => "Input",
            StdFile::Output => "Output",
            StdFile::ErrOutput => "ErrOutput",
        }
    }
}

/// A name in `System`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SystemName {
    Type(Ty),
    True,
    False,
    Func(Builtin),
    Proc(BuiltinProc),
    /// `KeyEquals` / `KeyHash` (`docs/spec/equality.md` chapter 4) and `KeyCompare`
    /// (`docs/spec/collections.md` 10.2): built-in generic routines.
    Key(super::hir::KeyOp),
    /// `ExitCode` (`docs/spec/semantics.md` 5.3): the `System` global variable.
    ExitCode,
    /// `MaxInt`: the `Integer` constant 2147483647.
    MaxInt,
    /// `sLineBreak`: the `string` constant `#10` (`docs/spec/semantics.md` 5.3, 6.1).
    LineBreak,
    /// `Input` / `Output` / `ErrOutput` (`docs/spec/semantics.md` 6.1).
    StdFile(StdFile),
    /// `RandSeed` (requirements §8.9): read, the seed of the sequence of `Random`; assigned, a
    /// new sequence from the value.
    RandSeed,
    /// Reserved for M3 or later (the planned milestone).
    Reserved(&'static str),
    /// A removed name (with its code).
    Deleted(Code),
}

/// The names of `System` built into the compiler besides its types ([`Ty::from_name`]), its
/// exception classes ([`builtin_exception`]) and its helpers, as declared: the spelling is the
/// one shown, and the formatter writes the names so (`docs/spec/fmt.md` chapter 4). Looked up
/// ignoring ASCII case.
const SYSTEM_NAMES: &[(&str, SystemName)] = &[
    // The root class (`docs/spec/objects.md` chapter 5)
    (
        "TObject",
        SystemName::Type(Ty::Class(super::types::TOBJECT)),
    ),
    // The root of the reference counted classes (`docs/spec/objects.md` 2.1)
    (
        "TRefObject",
        SystemName::Type(Ty::Class(super::types::TREFOBJECT)),
    ),
    // Another name for `TRefObject` (`docs/spec/objects.md` 7.2)
    (
        "TInterfacedObject",
        SystemName::Type(Ty::Class(super::types::TREFOBJECT)),
    ),
    // The root of the attribute classes (`docs/spec/attributes.md` 4.1)
    (
        "TCustomAttribute",
        SystemName::Type(Ty::Class(super::types::TCUSTOMATTRIBUTE)),
    ),
    // The root of the interfaces (`docs/spec/objects.md` 7.2)
    (
        "IInterface",
        SystemName::Type(Ty::Intf(super::types::IINTERFACE)),
    ),
    // Another name for `IInterface`
    (
        "IUnknown",
        SystemName::Type(Ty::Intf(super::types::IINTERFACE)),
    ),
    // The range written as an index of a default array property (`docs/spec/objects.md` 12.3)
    (
        "TIndexRange",
        SystemName::Type(Ty::Record(super::types::TINDEXRANGE)),
    ),
    // An element of `EAssertionFailed.Values` (`docs/spec/exceptions.md` 2.1)
    (
        "TAssertionValue",
        SystemName::Type(Ty::Record(super::types::TASSERTIONVALUE)),
    ),
    // `reference to procedure` (`docs/spec/objects.md` 9.9)
    ("TProc", SystemName::Type(Ty::Callable(super::types::TPROC))),
    // `docs/spec/rtti.md` 2.3
    (
        "TTypeKind",
        SystemName::Type(Ty::Enum(super::types::TTYPEKIND)),
    ),
    // `class of TObject` (`docs/spec/objects.md` 2.8)
    (
        "TClass",
        SystemName::Type(Ty::ClassRef(super::types::TCLASS)),
    ),
    ("True", SystemName::True),
    ("False", SystemName::False),
    ("Length", SystemName::Func(Builtin::Length)),
    ("Copy", SystemName::Func(Builtin::Copy)),
    ("Pos", SystemName::Func(Builtin::Pos)),
    ("Ord", SystemName::Func(Builtin::Ord)),
    ("Chr", SystemName::Func(Builtin::Chr)),
    ("Abs", SystemName::Func(Builtin::Abs)),
    ("ParamCount", SystemName::Func(Builtin::ParamCount)),
    ("ExceptObject", SystemName::Func(Builtin::ExceptObject)),
    ("ParamStr", SystemName::Func(Builtin::ParamStr)),
    ("Low", SystemName::Func(Builtin::Low)),
    ("High", SystemName::Func(Builtin::High)),
    ("Default", SystemName::Func(Builtin::Default)),
    ("Write", SystemName::Proc(BuiltinProc::Write)),
    ("WriteLn", SystemName::Proc(BuiltinProc::WriteLn)),
    ("ReadLn", SystemName::Proc(BuiltinProc::ReadLn)),
    ("Read", SystemName::Proc(BuiltinProc::Read)),
    ("Flush", SystemName::Proc(BuiltinProc::Flush)),
    ("Eof", SystemName::Func(Builtin::Eof)),
    ("Eoln", SystemName::Func(Builtin::Eoln)),
    ("Input", SystemName::StdFile(StdFile::Input)),
    ("Output", SystemName::StdFile(StdFile::Output)),
    ("ErrOutput", SystemName::StdFile(StdFile::ErrOutput)),
    ("sLineBreak", SystemName::LineBreak),
    ("Inc", SystemName::Proc(BuiltinProc::Inc)),
    ("Dec", SystemName::Proc(BuiltinProc::Dec)),
    ("Assert", SystemName::Proc(BuiltinProc::Assert)),
    ("Halt", SystemName::Proc(BuiltinProc::Halt)),
    ("Exit", SystemName::Proc(BuiltinProc::Exit)),
    ("Break", SystemName::Proc(BuiltinProc::Break)),
    ("Continue", SystemName::Proc(BuiltinProc::Continue)),
    ("SetLength", SystemName::Proc(BuiltinProc::SetLength)),
    ("Include", SystemName::Proc(BuiltinProc::Include)),
    ("Exclude", SystemName::Proc(BuiltinProc::Exclude)),
    ("Assigned", SystemName::Func(Builtin::Assigned)),
    ("Succ", SystemName::Func(Builtin::Succ)),
    ("Pred", SystemName::Func(Builtin::Pred)),
    ("Sqrt", SystemName::Func(Builtin::Sqrt)),
    ("Sin", SystemName::Func(Builtin::Sin)),
    ("Cos", SystemName::Func(Builtin::Cos)),
    ("ArcTan", SystemName::Func(Builtin::ArcTan)),
    ("Ln", SystemName::Func(Builtin::Ln)),
    ("Exp", SystemName::Func(Builtin::Exp)),
    ("Int", SystemName::Func(Builtin::Int)),
    ("Frac", SystemName::Func(Builtin::Frac)),
    ("HashCombine", SystemName::Func(Builtin::HashCombine)),
    ("KeyEquals", SystemName::Key(super::hir::KeyOp::Equals)),
    ("KeyHash", SystemName::Key(super::hir::KeyOp::Hash)),
    ("KeyCompare", SystemName::Key(super::hir::KeyOp::Compare)),
    ("Sqr", SystemName::Func(Builtin::Sqr)),
    ("Pi", SystemName::Func(Builtin::Pi)),
    ("Trunc", SystemName::Func(Builtin::Trunc)),
    ("Round", SystemName::Func(Builtin::Round)),
    ("Odd", SystemName::Func(Builtin::Odd)),
    ("UpCase", SystemName::Func(Builtin::UpCase)),
    ("SizeOf", SystemName::Func(Builtin::SizeOf)),
    ("Concat", SystemName::Func(Builtin::Concat)),
    ("Insert", SystemName::Proc(BuiltinProc::Insert)),
    ("Delete", SystemName::Proc(BuiltinProc::Delete)),
    ("Exchange", SystemName::Proc(BuiltinProc::Exchange)),
    ("ExitCode", SystemName::ExitCode),
    ("MaxInt", SystemName::MaxInt),
    ("TypeInfo", SystemName::Func(Builtin::TypeInfo)),
    ("Random", SystemName::Func(Builtin::Random)),
    ("Randomize", SystemName::Proc(BuiltinProc::Randomize)),
    ("RandSeed", SystemName::RandSeed),
];

pub fn lookup_system(lower: &str) -> Option<SystemName> {
    if let Some(t) = Ty::from_name(lower).or_else(|| builtin_exception(lower)) {
        return Some(SystemName::Type(t));
    }
    if let Some(h) = super::helpers::builtin_helper_id(lower) {
        // A built-in helper (`docs/spec/objects.md` 10.7)
        return Some(SystemName::Type(Ty::Helper(h)));
    }
    if let Some((_, name)) = SYSTEM_NAMES
        .iter()
        .find(|(n, _)| n.eq_ignore_ascii_case(lower))
    {
        return Some(*name);
    }
    if let Some(m) = reserved_milestone(lower) {
        return Some(SystemName::Reserved(m));
    }
    deleted_code(lower).map(SystemName::Deleted)
}

/// The names of `System` built into the compiler, as declared: those [`lookup_system`] finds,
/// but for the reserved and the removed names, and the generic types of `System` (`TArray`,
/// `TProc<T>`, ...) and its types of dates. The formatter's table of names is made from them
/// (`docs/spec/fmt.md` chapter 4).
pub fn system_names() -> impl Iterator<Item = &'static str> {
    super::types::TYPE_NAMES
        .iter()
        .map(|(n, _)| *n)
        .chain(
            crate::bytecode::BUILTIN_EXCEPTIONS
                .iter()
                .map(|(_, n, _, _)| *n),
        )
        .chain(super::helpers::builtin_helper_names())
        .chain(SYSTEM_NAMES.iter().map(|(n, _)| *n))
        .chain(SYSTEM_GENERICS.iter().map(|(n, ..)| *n))
        .chain(["TArray"])
        .chain(puy_stdlib::DATE_TYPE_NAMES)
}

/// The named built-in helpers of `System` (`docs/spec/objects.md` 10.7): the name, the type it is
/// for, and the declaration of the member the compiler gives it, for `puy doc`.
pub fn built_in_helpers() -> impl Iterator<Item = (&'static str, Ty, &'static str)> {
    super::helpers::builtin_helpers().map(|(name, target, member)| {
        let declaration = match member {
            super::types::BuiltinHelper::ToString => "function ToString: string;",
            // No `GetLength` exists: the name only shows that the property is read-only
            // (`docs/spec/doc-comments.md` 4.6).
            super::types::BuiltinHelper::Length => "property Length: Integer read GetLength;",
        };
        (name, target, declaration)
    })
}

/// The generic procedural types of `System` (`docs/spec/generics.md` 6.2), as declared, with
/// the numbers of type parameters each is declared with and whether its last type parameter is
/// the type of its result.
pub(super) const SYSTEM_GENERICS: &[(&str, &[usize], bool)] = &[
    ("TProc", &[1, 2, 3, 4], false),
    ("TFunc", &[1, 2, 3, 4, 5], true),
    ("TPredicate", &[1], false),
];

/// The built-ins only the units of the standard library see (`docs/spec/collections.md` 12.1,
/// `docs/spec/bytecode.md` 2.22): looked up after the names of `System`, and only there.
pub fn lookup_stdlib_only(lower: &str) -> Option<SystemName> {
    Some(match lower {
        "arraymoverange" => SystemName::Proc(BuiltinProc::ArrayMoveRange),
        "freeifclass" => SystemName::Proc(BuiltinProc::FreeIfClass),
        "checkdefaultorder" => SystemName::Proc(BuiltinProc::CheckDefaultOrder),
        "checkclasstype" => SystemName::Proc(BuiltinProc::CheckClassType),
        "sameinstance" => SystemName::Func(Builtin::IsSameInstance),
        "objectclassname" => SystemName::Func(Builtin::ObjectClassName),
        "isrefcountedobject" => SystemName::Func(Builtin::IsRefCountedObject),
        "isoverridden" => SystemName::Func(Builtin::IsOverridden),
        "hashfind" => SystemName::Func(Builtin::HashFind),
        "hashlookup" => SystemName::Func(Builtin::HashLookup),
        "hashappend" => SystemName::Func(Builtin::HashAppend),
        "hashremove" => SystemName::Func(Builtin::HashRemove),
        "isplainkey" => SystemName::Func(Builtin::IsPlainKey),
        "hashrelink" => SystemName::Proc(BuiltinProc::HashRelink),
        "isplainorder" => SystemName::Func(Builtin::IsPlainOrder),
        "holdsreference" => SystemName::Func(Builtin::HoldsReference),
        "arraysortrange" => SystemName::Proc(BuiltinProc::ArraySortRange),
        "arraycopyrange" => SystemName::Proc(BuiltinProc::ArrayCopyRange),
        "arrayfillrange" => SystemName::Proc(BuiltinProc::ArrayFillRange),
        "requestleakreport" => SystemName::Proc(BuiltinProc::RequestLeakReport),
        "singletobits" => SystemName::Func(Builtin::SingleToBits),
        "bitstosingle" => SystemName::Func(Builtin::BitsToSingle),
        "doubletobits" => SystemName::Func(Builtin::DoubleToBits),
        "bitstodouble" => SystemName::Func(Builtin::BitsToDouble),
        "charclass" => SystemName::Func(Builtin::CharClass),
        "unicodecategory" => SystemName::Func(Builtin::UnicodeCategory),
        "codepointclass" => SystemName::Func(Builtin::CodePointClass),
        "numericvalue" => SystemName::Func(Builtin::NumericValue),
        "mathfunc1" => SystemName::Func(Builtin::MathFunc1),
        "mathfunc2" => SystemName::Func(Builtin::MathFunc2),
        "displayfloat" => SystemName::Func(Builtin::DisplayFloat),
        "clocknow" => SystemName::Func(Builtin::ClockNow),
        "clockmono" => SystemName::Func(Builtin::ClockMono),
        "clockcontrol" => SystemName::Func(Builtin::ClockControl),
        "clocksleep" => SystemName::Func(Builtin::ClockSleep),
        "addsuppressed" => SystemName::Func(Builtin::AddSuppressed),
        "taskspawn" => SystemName::Func(Builtin::TaskSpawn),
        "taskcurrent" => SystemName::Func(Builtin::TaskCurrent),
        "waittokennew" => SystemName::Func(Builtin::WaitTokenNew),
        "waittokenwait" => SystemName::Func(Builtin::WaitTokenWait),
        "waittokenwaitfor" => SystemName::Func(Builtin::WaitTokenWaitFor),
        "waittokenwake" => SystemName::Func(Builtin::WaitTokenWake),
        "taskyield" => SystemName::Func(Builtin::TaskYield),
        "taskalive" => SystemName::Func(Builtin::TaskAlive),
        "taskrethrowtrace" => SystemName::Func(Builtin::TaskRethrowTrace),
        "scopepush" => SystemName::Func(Builtin::ScopePush),
        "scopepop" => SystemName::Func(Builtin::ScopePop),
        "taskcancel" => SystemName::Func(Builtin::TaskCancel),
        "taskcheckcanceled" => SystemName::Func(Builtin::TaskCheckCanceled),
        "taskstat" => SystemName::Func(Builtin::TaskStat),
        "scopecancel" => SystemName::Func(Builtin::ScopeCancel),
        "taskunretrieved" => SystemName::Func(Builtin::TaskUnretrieved),
        "taskdump" => SystemName::Func(Builtin::TaskDump),
        "waittokenwaittasks" => SystemName::Func(Builtin::WaitTokenWaitTasks),
        "selectrandom" => SystemName::Func(Builtin::SelectRandom),
        "waittokenselect" => SystemName::Func(Builtin::WaitTokenSelect),
        "lockowner" => SystemName::Func(Builtin::LockOwner),
        "waittokenwaitlock" => SystemName::Func(Builtin::WaitTokenWaitLock),
        "sharedcreate" => SystemName::Func(Builtin::SharedCreate),
        "frozenid" => SystemName::Func(Builtin::FrozenId),
        "isolatespawn" => SystemName::Func(Builtin::IsolateSpawn),
        "isolateawait" => SystemName::Func(Builtin::IsolateAwait),
        "isolategetresult" => SystemName::Func(Builtin::IsolateGetResult),
        "isolaterethrowtrace" => SystemName::Func(Builtin::IsolateRethrowTrace),
        "isolateinfo" => SystemName::Func(Builtin::IsolateInfo),
        "isolatecancel" => SystemName::Func(Builtin::IsolateCancel),
        "isolateunretrieved" => SystemName::Func(Builtin::IsolateUnretrieved),
        "isolatename" => SystemName::Func(Builtin::IsolateName),
        "isolatesetlimit" => SystemName::Func(Builtin::IsolateSetLimit),
        "processsetlimit" => SystemName::Func(Builtin::ProcessSetLimit),
        "channelop" => SystemName::Func(Builtin::ChannelOp),
        "channelsend" => SystemName::Func(Builtin::ChannelSend),
        "channeltake" => SystemName::Func(Builtin::ChannelTake),
        "channelheld" => SystemName::Func(Builtin::ChannelHeld),
        "poolsubmit" => SystemName::Func(Builtin::PoolSubmit),
        "poolawait" => SystemName::Func(Builtin::PoolAwait),
        "poolop" => SystemName::Func(Builtin::PoolOp),
        "pooltake" => SystemName::Func(Builtin::PoolTake),
        "poolput" => SystemName::Func(Builtin::PoolPut),
        "logthreshold" => SystemName::Func(Builtin::LogThreshold),
        "logwrite" => SystemName::Func(Builtin::LogWrite),
        "logscope" => SystemName::Func(Builtin::LogScope),
        "logemit" => SystemName::Func(Builtin::LogEmit),
        "logformatjson" => SystemName::Func(Builtin::LogFormatJson),
        "trregister" => SystemName::Func(Builtin::TrRegister),
        "trinfo" => SystemName::Func(Builtin::TrInfo),
        "trselect" => SystemName::Func(Builtin::TrSelect),
        "trplural" => SystemName::Func(Builtin::TrPlural),
        "frozenfind" => SystemName::Func(Builtin::FrozenFind),
        "frozenlookup" => SystemName::Func(Builtin::FrozenLookup),
        "isfrozenkey" => SystemName::Func(Builtin::IsFrozenKey),
        "fulltypename" => SystemName::Func(Builtin::FullTypeName),
        "localoffset" => SystemName::Func(Builtin::LocalOffset),
        "raiseconverterror" => SystemName::Func(Builtin::RaiseConvertError),
        "bytescopy" => SystemName::Func(Builtin::BytesCopy),
        "bytesfill" => SystemName::Func(Builtin::BytesFill),
        "consoleread" => SystemName::Func(Builtin::ConsoleRead),
        "consolewrite" => SystemName::Func(Builtin::ConsoleWrite),
        "consolewriteerror" => SystemName::Func(Builtin::ConsoleWriteError),
        "rttitypefield" => SystemName::Func(Builtin::RttiTypeField),
        "rttimemberfield" => SystemName::Func(Builtin::RttiMemberField),
        "rttiname" => SystemName::Func(Builtin::RttiName),
        "rttifindtype" => SystemName::Func(Builtin::RttiFindType),
        "rttitypecount" => SystemName::Func(Builtin::RttiTypeCount),
        "rttifieldget" => SystemName::Func(Builtin::RttiFieldGet),
        "rttifieldset" => SystemName::Func(Builtin::RttiFieldSet),
        "rtticlasstype" => SystemName::Func(Builtin::RttiClassType),
        "rtticlassof" => SystemName::Func(Builtin::RttiClassOf),
        "rttimethodref" => SystemName::Func(Builtin::RttiMethodRef),
        "rttipropref" => SystemName::Func(Builtin::RttiPropRef),
        "rttibridge" => SystemName::Func(Builtin::RttiBridge),
        "rttiattrfunc" => SystemName::Func(Builtin::RttiAttrFunc),
        "rttiargset" => SystemName::Func(Builtin::RttiArgSet),
        "typeinfonumber" => SystemName::Func(Builtin::TypeInfoNumber),
        "typeinfoofnumber" => SystemName::Func(Builtin::TypeInfoOfNumber),
        "valuewrap" => SystemName::Func(Builtin::ValueWrap),
        "valueis" => SystemName::Func(Builtin::ValueIs),
        "valuecast" => SystemName::Func(Builtin::ValueCast),
        "valuematch" => SystemName::Func(Builtin::ValueMatch),
        "valuetostring" => SystemName::Func(Builtin::ValueToString),
        "valueread" => SystemName::Func(Builtin::ValueRead),
        "valuereaddouble" => SystemName::Func(Builtin::ValueReadDouble),
        "valuereadcurrency" => SystemName::Func(Builtin::ValueReadCurrency),
        "valuereadstring" => SystemName::Func(Builtin::ValueReadString),
        "typekindof" => SystemName::Func(Builtin::TypeKindOf),
        "valuearraylength" => SystemName::Func(Builtin::ValueArrayLength),
        "valuearraytype" => SystemName::Func(Builtin::ValueArrayType),
        "valuearraybits" => SystemName::Func(Builtin::ValueArrayBits),
        "valuearrayref" => SystemName::Func(Builtin::ValueArrayRef),
        "valuearrayelemtype" => SystemName::Func(Builtin::ValueArrayElemType),
        "valuearrayvalue" => SystemName::Func(Builtin::ValueArrayValue),
        "valuearraysetvalue" => SystemName::Func(Builtin::ValueArraySetValue),
        "valuearrayset" => SystemName::Func(Builtin::ValueArraySet),
        "valuemake" => SystemName::Func(Builtin::ValueMake),
        "valuetest" => SystemName::Func(Builtin::ValueTest),
        _ => return None,
    })
}

/// A built-in exception class (`docs/spec/exceptions.md` chapter 2; in `System`, and also named
/// through `System.SysUtils`).
pub fn builtin_exception(lower: &str) -> Option<Ty> {
    crate::bytecode::BUILTIN_EXCEPTIONS
        .iter()
        .find(|(_, name, _, _)| name.eq_ignore_ascii_case(lower))
        .map(|(i, ..)| Ty::Class(TypeId(*i)))
}

/// A name in `System.SysUtils`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SysUtilsName {
    Func(Builtin),
    Proc(BuiltinProc),
    /// `TReplaceFlag` / `TReplaceFlags` of `StringReplace` (`docs/spec/semantics.md` 5.3).
    ReplaceFlag,
    ReplaceFlags,
    /// `TCaseMapping` / `TCaseFold` of the `Ansi*` case routines (`docs/spec/semantics.md` 5.3).
    CaseMapping,
    CaseFold,
    /// `TIOErrorKind`, the type of `EInOutError.ErrorKind` (`docs/spec/exceptions.md` 2.2).
    IOErrorKind,
}

/// Names in `System.SysUtils`.
pub fn lookup_sysutils(lower: &str) -> Option<SysUtilsName> {
    match lower {
        "treplaceflag" => return Some(SysUtilsName::ReplaceFlag),
        "treplaceflags" => return Some(SysUtilsName::ReplaceFlags),
        "tcasemapping" => return Some(SysUtilsName::CaseMapping),
        "tcasefold" => return Some(SysUtilsName::CaseFold),
        "tioerrorkind" => return Some(SysUtilsName::IOErrorKind),
        "freeandnil" => return Some(SysUtilsName::Proc(BuiltinProc::FreeAndNil)),
        _ => {}
    }
    lookup_sysutils_func(lower).map(SysUtilsName::Func)
}

/// Routines in `System.SysUtils`.
fn lookup_sysutils_func(lower: &str) -> Option<Builtin> {
    Some(match lower {
        "inttostr" => Builtin::IntToStr,
        "strtoint" => Builtin::StrToInt,
        "strtoint64" => Builtin::StrToInt64,
        "strtointdef" => Builtin::StrToIntDef,
        "uppercase" => Builtin::UpperCase,
        "lowercase" => Builtin::LowerCase,
        "trim" => Builtin::Trim,
        "getenvironmentvariable" => Builtin::GetEnvironmentVariable,
        "floattostr" => Builtin::FloatToStr,
        "strtofloat" => Builtin::StrToFloat,
        "format" => Builtin::Format,
        "inttohex" => Builtin::IntToHex,
        "strtobool" => Builtin::StrToBool,
        "booltostr" => Builtin::BoolToStr,
        "trimleft" => Builtin::TrimLeft,
        "trimright" => Builtin::TrimRight,
        "sametext" => Builtin::SameText,
        "comparetext" => Builtin::CompareText,
        "comparestr" => Builtin::CompareStr,
        "stringreplace" => Builtin::StringReplace,
        "stringofchar" => Builtin::StringOfChar,
        "quotedstr" => Builtin::QuotedStr,
        "trystrtoint" => Builtin::TryStrToInt,
        "supports" => Builtin::Supports,
        "ansiuppercase" => Builtin::AnsiUpperCase,
        "ansilowercase" => Builtin::AnsiLowerCase,
        "ansisametext" => Builtin::AnsiSameText,
        "ansicomparetext" => Builtin::AnsiCompareText,
        _ => return None,
    })
}

/// Names reserved for M3 or later (the table in chapter 5).
fn reserved_milestone(lower: &str) -> Option<&'static str> {
    // The names and their milestones; none is reserved now
    const RESERVED: &[(&str, &str)] = &[];
    RESERVED.iter().find(|(n, _)| *n == lower).map(|(_, m)| *m)
}

/// Removed names (the table in chapter 8).
fn deleted_code(lower: &str) -> Option<Code> {
    Some(match lower {
        "shortstring" | "ansistring" | "widestring" | "rawbytestring" | "pchar" | "pansichar"
        | "pwidechar" | "ansichar" => Code::E(3003),
        "pointer" | "new" | "dispose" | "getmem" | "freemem" | "exceptaddr" | "addr" => {
            Code::E(3004)
        }
        "text" | "textfile" | "assignfile" | "closefile" | "reset" | "rewrite" | "append"
        | "blockread" | "blockwrite" | "ioresult" => Code::E(3006),
        "variant" | "olevariant" => Code::E(3007),
        "real48" | "comp" => Code::E(3013),
        "tvarrec" => Code::E(3015),
        "acquireexceptionobject" | "releaseexceptionobject" => Code::E(3016),
        "idispatch" => Code::E(3010),
        "taggregatedobject" | "tcontainedobject" => Code::E(3020),
        _ => return None,
    })
}

/// `notes` for removed features (`docs/spec/diagnostics.md` 4.10).
pub fn deleted_note(code: Code) -> &'static str {
    match code {
        Code::E(3000) => "use an inline variable (`var R := …;`) and qualify the fields with it",
        Code::E(3001) => "use `Break`, `Continue`, `Exit` or an exception instead",
        Code::E(3002) => "use a `record` or a `class` instead",
        Code::E(3003) => {
            "use `string`; for bytes use `TBytes`, and for UTF-8 data use `UTF8String`"
        }
        Code::E(3004) => "use a class, a dynamic array or a `var` parameter instead",
        Code::E(3006) => "use streams or `TFile` instead",
        Code::E(3007) => "Puy has no `Variant`; use a specific type",
        Code::E(3010) => "Puy does not support COM",
        Code::E(3011) => "Puy has no DLLs; extend it with the Rust extension mechanism instead",
        Code::E(3013) => "use `Double` or `Int64` instead",
        Code::E(3014) => "use a class derived from `TRefObject` instead",
        Code::E(3015) => "use `TValue` instead",
        Code::E(3016) => {
            "store a reference to the exception in a variable instead; exception objects are reference counted"
        }
        Code::E(3019) => "assign `nil` instead; reference counted objects are freed automatically",
        Code::E(3020) => "use `TRefObject` instead",
        Code::E(3021) => "raise an object whose class derives from `Exception`",
        _ => "",
    }
}

/// Parameters (name and type) and return type of a built-in function.
pub fn builtin_signature(func: Builtin) -> (&'static [(&'static str, Ty)], Ty) {
    match func {
        Builtin::Length => (&[("S", Ty::String)], Ty::Integer),
        Builtin::Copy => (
            &[
                ("S", Ty::String),
                ("Index", Ty::Integer),
                ("Count", Ty::Integer),
            ],
            Ty::String,
        ),
        Builtin::Pos => (&[("Sub", Ty::String), ("S", Ty::String)], Ty::Integer),
        Builtin::Ord => (&[("X", Ty::Error)], Ty::Integer),
        Builtin::Chr => (&[("X", Ty::Word)], Ty::Char),
        Builtin::Abs => (&[("X", Ty::Error)], Ty::Error),
        Builtin::ParamCount => (&[], Ty::Integer),
        Builtin::ExceptObject => (&[], Ty::Class(super::types::EXCEPTION)),
        Builtin::ParamStr => (&[("I", Ty::Integer)], Ty::String),
        Builtin::IntToStr => (&[("X", Ty::Int64)], Ty::String),
        Builtin::UIntToStr => (&[("X", Ty::UInt64)], Ty::String),
        Builtin::StrToInt => (&[("S", Ty::String)], Ty::Integer),
        Builtin::StrToInt64 => (&[("S", Ty::String)], Ty::Int64),
        Builtin::StrToIntDef => (&[("S", Ty::String), ("Default", Ty::Integer)], Ty::Integer),
        Builtin::UpperCase | Builtin::LowerCase | Builtin::Trim => {
            (&[("S", Ty::String)], Ty::String)
        }
        Builtin::GetEnvironmentVariable => (&[("Name", Ty::String)], Ty::String),
        Builtin::Default => (&[("T", Ty::Error)], Ty::Error),
        Builtin::Low | Builtin::High => (&[("X", Ty::Error)], Ty::Error),
        Builtin::Assigned => (&[("X", Ty::Error)], Ty::Boolean),
        Builtin::IsRefCountedObject => (&[("X", Ty::Error)], Ty::Boolean),
        Builtin::IsSameInstance => (&[("X", Ty::Error), ("Y", Ty::Error)], Ty::Boolean),
        Builtin::ObjectClassName => (&[("X", Ty::Error)], Ty::String),
        Builtin::IsOverridden => (&[("Method", Ty::Error)], Ty::Boolean),
        Builtin::SingleToBits => (&[("X", Ty::Single)], Ty::Cardinal),
        Builtin::BitsToSingle => (&[("X", Ty::Cardinal)], Ty::Single),
        Builtin::DoubleToBits => (&[("X", Ty::Double)], Ty::UInt64),
        Builtin::BitsToDouble => (&[("X", Ty::UInt64)], Ty::Double),
        Builtin::CharClass => (&[("C", Ty::Char)], Ty::Integer),
        Builtin::UnicodeCategory => (&[("CP", Ty::Integer)], Ty::Integer),
        Builtin::CodePointClass => (&[("CP", Ty::Integer)], Ty::Integer),
        Builtin::NumericValue => (&[("CP", Ty::Integer)], Ty::Double),
        Builtin::ClockNow => (&[], Ty::Int64),
        Builtin::ClockMono => (&[], Ty::Int64),
        Builtin::ClockControl => (&[("Kind", Ty::Integer), ("Value", Ty::Int64)], Ty::Integer),
        Builtin::ClockSleep => (&[("Nanos", Ty::Int64)], Ty::Integer),
        Builtin::TaskSpawn => (
            &[
                ("Proc", Ty::Callable(super::types::TPROC)),
                ("Parent", Ty::Int64),
                ("Trace", Ty::Boolean),
            ],
            Ty::Int64,
        ),
        Builtin::TaskCurrent | Builtin::WaitTokenNew => (&[], Ty::Int64),
        Builtin::WaitTokenWait => (&[("Token", Ty::Int64)], Ty::Integer),
        Builtin::WaitTokenWaitFor => (&[("Token", Ty::Int64), ("Task", Ty::Int64)], Ty::Integer),
        Builtin::WaitTokenWake => (&[("Token", Ty::Int64)], Ty::Boolean),
        Builtin::TaskYield => (&[], Ty::Integer),
        Builtin::TaskAlive => (&[("Task", Ty::Int64)], Ty::Boolean),
        Builtin::TaskRethrowTrace => (&[("E", Ty::Class(super::types::EXCEPTION))], Ty::Boolean),
        Builtin::ScopePush => (&[("Nanos", Ty::Int64), ("Abandon", Ty::Boolean)], Ty::Int64),
        Builtin::ScopePop | Builtin::TaskCheckCanceled => (&[], Ty::Integer),
        Builtin::TaskCancel => (&[("Task", Ty::Int64)], Ty::Boolean),
        Builtin::TaskStat => (&[("Kind", Ty::Integer)], Ty::Int64),
        Builtin::ScopeCancel => (&[("Scope", Ty::Int64)], Ty::Boolean),
        Builtin::TaskUnretrieved => (
            &[
                ("Task", Ty::Int64),
                ("E", Ty::Class(super::types::EXCEPTION)),
            ],
            Ty::Boolean,
        ),
        Builtin::TaskDump => (&[], Ty::String),
        Builtin::WaitTokenWaitTasks => (
            &[
                ("Token", Ty::Int64),
                ("Tasks", Ty::Error),
                ("All", Ty::Boolean),
            ],
            Ty::Integer,
        ),
        Builtin::SelectRandom => (&[("N", Ty::Integer)], Ty::Integer),
        Builtin::WaitTokenSelect => (
            &[
                ("Token", Ty::Int64),
                ("Tasks", Ty::Error),
                ("At", Ty::Int64),
            ],
            Ty::Integer,
        ),
        Builtin::LockOwner => (
            &[
                ("Lock", Ty::Int64),
                ("Task", Ty::Int64),
                ("Hold", Ty::Boolean),
            ],
            Ty::Boolean,
        ),
        Builtin::WaitTokenWaitLock => (&[("Token", Ty::Int64), ("Lock", Ty::Int64)], Ty::Integer),
        Builtin::SharedCreate => (&[("X", Ty::Error)], Ty::Frozen),
        // Made by `property_read`, never called by name
        Builtin::SharedValue => (&[("R", Ty::Frozen)], Ty::Error),
        Builtin::FrozenId => (&[("R", Ty::Frozen)], Ty::Int64),
        // The entry of any procedural type, read as a value (`isolate_call`)
        Builtin::IsolateSpawn => (
            &[
                ("Entry", Ty::Error),
                ("Limit", Ty::Int64),
                ("Trace", Ty::Boolean),
                ("Name", Ty::String),
            ],
            Ty::Frozen,
        ),
        Builtin::IsolateAwait => (&[("Body", Ty::Frozen)], Ty::Integer),
        // Of the type of `X`, which is not evaluated (`isolate_call`)
        Builtin::IsolateGetResult => (&[("Body", Ty::Frozen), ("X", Ty::Error)], Ty::Error),
        Builtin::IsolateRethrowTrace => (&[("E", Ty::Class(super::types::EXCEPTION))], Ty::Boolean),
        Builtin::IsolateInfo => (&[("Kind", Ty::Integer)], Ty::Int64),
        Builtin::IsolateCancel => (&[("Body", Ty::Frozen)], Ty::Boolean),
        // `Random(N)` is checked apart (`random_call`): `N` of `Integer` or `Int64`
        Builtin::Random => (&[("MaxValue", Ty::Error)], Ty::Error),
        Builtin::RandSeed => (&[], Ty::Int64),
        Builtin::SetRandSeed => (&[("Seed", Ty::Int64)], Ty::Integer),
        Builtin::Randomize => (&[], Ty::Integer),
        Builtin::IsolateName => (&[], Ty::String),
        Builtin::IsolateSetLimit | Builtin::ProcessSetLimit => {
            (&[("Bytes", Ty::Int64)], Ty::Integer)
        }
        Builtin::ChannelOp => (
            &[
                ("Op", Ty::Integer),
                ("R", Ty::Frozen),
                ("Token", Ty::Int64),
                ("Index", Ty::Integer),
            ],
            Ty::Int64,
        ),
        // A value of any type (`isolate_call`)
        Builtin::ChannelSend => (
            &[
                ("R", Ty::Frozen),
                ("Mode", Ty::Integer),
                ("Token", Ty::Int64),
                ("A", Ty::Error),
            ],
            Ty::Integer,
        ),
        // Of the type of `X`, which is not evaluated (`isolate_call`)
        Builtin::ChannelTake => (&[("R", Ty::Frozen), ("X", Ty::Error)], Ty::Error),
        Builtin::ChannelHeld => (&[("X", Ty::Error)], Ty::Error),
        // The procedural values and the array of any type (`isolate_call`)
        Builtin::PoolSubmit => (
            &[
                ("Batch", Ty::Int64),
                ("Index", Ty::Int64),
                ("Main", Ty::Error),
                ("Runner", Ty::Error),
                ("Fn", Ty::Error),
                ("Items", Ty::Error),
            ],
            Ty::Integer,
        ),
        Builtin::PoolAwait => (&[("Batch", Ty::Int64)], Ty::Int64),
        Builtin::PoolOp => (&[("Op", Ty::Integer), ("X", Ty::Int64)], Ty::Int64),
        Builtin::LogThreshold => (&[("Logger", Ty::String)], Ty::Integer),
        // The arrays are checked by `hash_table_call` (`Keys` of `string`, `Values` of `TValue`,
        // `Shape` of `Integer`)
        Builtin::LogWrite => (
            &[
                ("Level", Ty::Integer),
                ("Logger", Ty::String),
                ("Msg", Ty::String),
                ("Keys", Ty::Error),
                ("Values", Ty::Error),
                ("Shape", Ty::Error),
            ],
            Ty::Integer,
        ),
        Builtin::LogScope => (
            &[
                ("Op", Ty::Integer),
                ("Scope", Ty::Class(super::types::TOBJECT)),
            ],
            Ty::Class(super::types::TOBJECT),
        ),
        // The arrays are checked by `hash_table_call` (`Head` of `Int64`, `Texts` and `Keys` of
        // `string`, `Values` of `TValue`, `Shape` of `Integer`)
        Builtin::LogEmit | Builtin::LogFormatJson => (
            &[
                ("Head", Ty::Error),
                ("Texts", Ty::Error),
                ("Keys", Ty::Error),
                ("Values", Ty::Error),
                ("Shape", Ty::Error),
                ("Error", Ty::Class(super::types::TOBJECT)),
            ],
            if func == Builtin::LogFormatJson {
                Ty::String
            } else {
                Ty::Int64
            },
        ),
        Builtin::TrRegister => (
            &[
                ("Language", Ty::String),
                ("Path", Ty::String),
                ("Text", Ty::String),
                ("Parse", Ty::Boolean),
            ],
            Ty::String,
        ),
        Builtin::TrInfo => (&[("Op", Ty::Integer), ("Language", Ty::String)], Ty::String),
        Builtin::TrSelect => (
            &[
                ("Op", Ty::Integer),
                ("Language", Ty::String),
                ("Token", Ty::Int64),
            ],
            Ty::Int64,
        ),
        Builtin::TrPlural => (
            &[
                ("Context", Ty::String),
                ("HasContext", Ty::Boolean),
                ("Singular", Ty::String),
                ("Plural", Ty::String),
                ("N", Ty::Int64),
            ],
            Ty::String,
        ),
        // Of the type of `X`, which is not evaluated (`isolate_call`)
        Builtin::PoolTake => (
            &[
                ("Which", Ty::Integer),
                ("Batch", Ty::Int64),
                ("X", Ty::Error),
            ],
            Ty::Error,
        ),
        // A value of any type (`isolate_call`)
        Builtin::PoolPut => (&[("Mode", Ty::Integer), ("V", Ty::Error)], Ty::Integer),
        Builtin::IsolateUnretrieved => (
            &[
                ("Body", Ty::Frozen),
                ("E", Ty::Class(super::types::EXCEPTION)),
            ],
            Ty::Integer,
        ),
        // The table is a `TShared<…>`, the key of any type (`frozen_table_call`)
        Builtin::FrozenFind => (
            &[
                ("Table", Ty::Error),
                ("Hash", Ty::Int64),
                ("Start", Ty::Integer),
            ],
            Ty::Integer,
        ),
        Builtin::FrozenLookup => (
            &[
                ("Table", Ty::Error),
                ("Hash", Ty::Int64),
                ("Key", Ty::Error),
            ],
            Ty::Integer,
        ),
        Builtin::IsFrozenKey => (&[("X", Ty::Error)], Ty::Boolean),
        Builtin::FullTypeName => (&[("X", Ty::Error)], Ty::String),
        Builtin::AddSuppressed => (
            &[
                ("E", Ty::Class(super::types::EXCEPTION)),
                ("X", Ty::Class(super::types::EXCEPTION)),
            ],
            Ty::Boolean,
        ),
        Builtin::LocalOffset => (&[("Nanos", Ty::Int64)], Ty::Integer),
        Builtin::RaiseConvertError => (&[("S", Ty::String), ("What", Ty::String)], Ty::Boolean),
        Builtin::BytesCopy => (
            &[
                ("Dst", Ty::Error),
                ("DstIndex", Ty::Integer),
                ("Src", Ty::Error),
                ("SrcIndex", Ty::Integer),
                ("Count", Ty::Integer),
            ],
            Ty::Integer,
        ),
        Builtin::BytesFill => (
            &[
                ("Dst", Ty::Error),
                ("Index", Ty::Integer),
                ("Count", Ty::Integer),
                ("Value", Ty::Byte),
            ],
            Ty::Integer,
        ),
        Builtin::ConsoleRead | Builtin::ConsoleWrite | Builtin::ConsoleWriteError => (
            &[
                ("Buffer", Ty::Error),
                ("Offset", Ty::Integer),
                ("Count", Ty::Integer),
            ],
            Ty::Integer,
        ),
        Builtin::TypeInfo => (&[("T", Ty::Error)], Ty::TypeInfo),
        Builtin::RttiTypeField => (
            &[
                ("Info", Ty::TypeInfo),
                ("Field", Ty::Integer),
                ("Index", Ty::Integer),
            ],
            Ty::Int64,
        ),
        Builtin::RttiMemberField => (
            &[
                ("Table", Ty::Integer),
                ("Index", Ty::Integer),
                ("Field", Ty::Integer),
            ],
            Ty::Int64,
        ),
        Builtin::RttiName => (&[("Index", Ty::Integer)], Ty::String),
        Builtin::RttiFindType => (&[("Name", Ty::String)], Ty::TypeInfo),
        Builtin::RttiTypeCount => (&[], Ty::Integer),
        Builtin::RttiFieldGet => (
            &[
                ("Table", Ty::Integer),
                ("Index", Ty::Integer),
                ("Instance", Ty::Error),
            ],
            Ty::Error,
        ),
        Builtin::RttiFieldSet => (
            &[
                ("Table", Ty::Integer),
                ("Index", Ty::Integer),
                ("Instance", Ty::Error),
                ("AValue", Ty::Error),
            ],
            Ty::Error,
        ),
        Builtin::ValueMake | Builtin::ValueTest => (
            &[
                ("Mode", Ty::Integer),
                ("Info", Ty::TypeInfo),
                ("Arg", Ty::Int64),
                ("V", Ty::Error),
            ],
            Ty::Error,
        ),
        Builtin::RttiClassType => (&[("C", Ty::ClassRef(TCLASS))], Ty::TypeInfo),
        Builtin::RttiClassOf => (&[("P", Ty::TypeInfo)], Ty::ClassRef(TCLASS)),
        // Their arguments are read by `Sema::value_builtin`
        Builtin::RttiMethodRef
        | Builtin::RttiPropRef
        | Builtin::RttiBridge
        | Builtin::RttiAttrFunc
        | Builtin::RttiArgSet => (&[], Ty::Error),
        Builtin::TypeInfoNumber => (&[("P", Ty::TypeInfo)], Ty::Integer),
        Builtin::TypeInfoOfNumber => (&[("N", Ty::Integer)], Ty::TypeInfo),
        Builtin::ValueWrap => (&[("X", Ty::Error), ("Info", Ty::TypeInfo)], Ty::Error),
        Builtin::ValueIs => (
            &[("T", Ty::Error), ("V", Ty::Error), ("Raise", Ty::Boolean)],
            Ty::Boolean,
        ),
        Builtin::ValueCast => (&[("T", Ty::Error), ("V", Ty::Error)], Ty::Error),
        Builtin::ValueToString | Builtin::ValueReadString => (
            &[
                ("AType", Ty::Integer),
                ("ABits", Ty::Int64),
                ("ARef", Ty::ValueRef),
            ],
            Ty::String,
        ),
        Builtin::ValueRead => (
            &[
                ("AType", Ty::Integer),
                ("ABits", Ty::Int64),
                ("ARef", Ty::ValueRef),
                ("Mode", Ty::Integer),
            ],
            Ty::Int64,
        ),
        Builtin::ValueReadDouble => (
            &[
                ("AType", Ty::Integer),
                ("ABits", Ty::Int64),
                ("ARef", Ty::ValueRef),
            ],
            Ty::Double,
        ),
        Builtin::ValueReadCurrency => (
            &[
                ("AType", Ty::Integer),
                ("ABits", Ty::Int64),
                ("ARef", Ty::ValueRef),
            ],
            Ty::Currency,
        ),
        Builtin::TypeKindOf => (&[("AType", Ty::Integer)], Ty::Integer),
        Builtin::ValueArrayLength => (
            &[("AType", Ty::Integer), ("ARef", Ty::ValueRef)],
            Ty::Integer,
        ),
        Builtin::ValueMatch => (
            &[
                ("AType", Ty::Integer),
                ("ABits", Ty::Int64),
                ("ARef", Ty::ValueRef),
                ("Target", Ty::Integer),
                ("Raise", Ty::Boolean),
            ],
            Ty::Boolean,
        ),
        Builtin::ValueArrayType | Builtin::ValueArrayElemType => (
            &[
                ("AType", Ty::Integer),
                ("ARef", Ty::ValueRef),
                ("Index", Ty::Integer),
            ],
            Ty::Integer,
        ),
        Builtin::ValueArrayBits => (
            &[
                ("AType", Ty::Integer),
                ("ARef", Ty::ValueRef),
                ("Index", Ty::Integer),
            ],
            Ty::Int64,
        ),
        Builtin::ValueArrayRef => (
            &[
                ("AType", Ty::Integer),
                ("ARef", Ty::ValueRef),
                ("Index", Ty::Integer),
            ],
            Ty::ValueRef,
        ),
        Builtin::ValueArraySet => (
            &[
                ("AType", Ty::Integer),
                ("ARef", Ty::ValueRef),
                ("Index", Ty::Integer),
                ("VBits", Ty::Int64),
                ("VRef", Ty::ValueRef),
            ],
            Ty::ValueRef,
        ),
        Builtin::FormatValues => (&[("Fmt", Ty::String), ("Args", Ty::Error)], Ty::String),
        Builtin::ValueArrayValue => (
            &[
                ("AType", Ty::Integer),
                ("ARef", Ty::ValueRef),
                ("Index", Ty::Integer),
            ],
            Ty::Error,
        ),
        Builtin::ValueArraySetValue => (
            &[
                ("AType", Ty::Integer),
                ("ARef", Ty::ValueRef),
                ("Index", Ty::Integer),
                ("AValue", Ty::Error),
            ],
            Ty::ValueRef,
        ),
        Builtin::HashFind => (
            &[
                ("Hash", Ty::Int64),
                ("Buckets", Ty::Error),
                ("Hashes", Ty::Error),
                ("Next", Ty::Error),
                ("Start", Ty::Integer),
            ],
            Ty::Integer,
        ),
        Builtin::HashLookup => (
            &[
                ("Key", Ty::Error),
                ("Buckets", Ty::Error),
                ("Hashes", Ty::Error),
                ("Next", Ty::Error),
                ("Keys", Ty::Error),
            ],
            Ty::Integer,
        ),
        Builtin::HashAppend => (
            &[
                ("Key", Ty::Error),
                ("Value", Ty::Error),
                ("Hash", Ty::Int64),
                ("Buckets", Ty::Error),
                ("Hashes", Ty::Error),
                ("Next", Ty::Error),
                ("Keys", Ty::Error),
                ("Values", Ty::Error),
                ("Used", Ty::Integer),
                ("Count", Ty::Integer),
                ("Version", Ty::Integer),
            ],
            Ty::Boolean,
        ),
        Builtin::HashRemove => (
            &[
                ("Index", Ty::Integer),
                ("Buckets", Ty::Error),
                ("Hashes", Ty::Error),
                ("Next", Ty::Error),
                ("Keys", Ty::Error),
                ("Values", Ty::Error),
                ("Used", Ty::Integer),
                ("Count", Ty::Integer),
                ("Version", Ty::Integer),
            ],
            Ty::Integer,
        ),
        Builtin::IsPlainKey => (&[("X", Ty::Error)], Ty::Boolean),
        Builtin::IsPlainOrder => (&[("X", Ty::Error)], Ty::Boolean),
        Builtin::HoldsReference => (&[("X", Ty::Error)], Ty::Boolean),
        Builtin::Succ | Builtin::Pred => (&[("X", Ty::Error)], Ty::Error),
        Builtin::Sqrt
        | Builtin::Sin
        | Builtin::Cos
        | Builtin::ArcTan
        | Builtin::Ln
        | Builtin::Exp
        | Builtin::Int
        | Builtin::Frac => (&[("X", Ty::Double)], Ty::Double),
        Builtin::MathFunc1 => (&[("Kind", Ty::Integer), ("X", Ty::Double)], Ty::Double),
        Builtin::MathFunc2 => (
            &[("Kind", Ty::Integer), ("X", Ty::Double), ("Y", Ty::Double)],
            Ty::Double,
        ),
        Builtin::DisplayFloat => (&[("X", Ty::Double)], Ty::String),
        Builtin::HashCombine => (&[("H", Ty::Int64), ("X", Ty::Int64)], Ty::Int64),
        Builtin::SameInstance => (&[("Self", Ty::Error), ("Obj", Ty::Error)], Ty::Boolean),
        Builtin::InstanceHash => (&[("Self", Ty::Error)], Ty::Int64),
        Builtin::Sqr => (&[("X", Ty::Error)], Ty::Error),
        Builtin::Pi => (&[], Ty::Double),
        Builtin::Trunc | Builtin::Round => (&[("X", Ty::Error)], Ty::Int64),
        Builtin::FloatToStr => (&[("Value", Ty::Error)], Ty::String),
        Builtin::StrToFloat => (&[("S", Ty::String)], Ty::Double),
        Builtin::Odd => (&[("X", Ty::Error)], Ty::Boolean),
        Builtin::UpCase => (&[("Ch", Ty::Char)], Ty::Char),
        Builtin::SizeOf => (&[("X", Ty::Error)], Ty::Integer),
        Builtin::Concat => (&[("S", Ty::Error)], Ty::Error),
        Builtin::Format => (&[("Fmt", Ty::String), ("Args", Ty::Error)], Ty::String),
        Builtin::IntToHex => (&[("Value", Ty::Error), ("Digits", Ty::Integer)], Ty::String),
        Builtin::StrToBool => (&[("S", Ty::String)], Ty::Boolean),
        Builtin::BoolToStr => (
            &[("B", Ty::Boolean), ("UseBoolStrs", Ty::Boolean)],
            Ty::String,
        ),
        Builtin::TrimLeft | Builtin::TrimRight | Builtin::QuotedStr => {
            (&[("S", Ty::String)], Ty::String)
        }
        Builtin::SameText => (&[("S1", Ty::String), ("S2", Ty::String)], Ty::Boolean),
        Builtin::CompareText | Builtin::CompareStr => {
            (&[("S1", Ty::String), ("S2", Ty::String)], Ty::Integer)
        }
        Builtin::StringReplace => (
            &[
                ("S", Ty::String),
                ("OldPattern", Ty::String),
                ("NewPattern", Ty::String),
                ("Flags", Ty::Error),
            ],
            Ty::String,
        ),
        Builtin::StringOfChar => (&[("Ch", Ty::Char), ("Count", Ty::Integer)], Ty::String),
        Builtin::TryStrToInt => (&[("S", Ty::String), ("Value", Ty::Integer)], Ty::Boolean),
        Builtin::Supports => (
            &[
                ("Instance", Ty::Error),
                ("IID", Ty::Error),
                ("Intf", Ty::Error),
            ],
            Ty::Boolean,
        ),
        // The last parameter is `TCaseMapping` / `TCaseFold` (in the type table only once used)
        Builtin::AnsiUpperCase | Builtin::AnsiLowerCase => {
            (&[("S", Ty::String), ("Mapping", Ty::Error)], Ty::String)
        }
        Builtin::AnsiSameText => (
            &[("S1", Ty::String), ("S2", Ty::String), ("Fold", Ty::Error)],
            Ty::Boolean,
        ),
        Builtin::AnsiCompareText => (
            &[("S1", Ty::String), ("S2", Ty::String), ("Fold", Ty::Error)],
            Ty::Integer,
        ),
        // `Eof(Input)` / `Eoln(Input)`: the optional `Input` is removed before the call is lowered
        Builtin::Eof | Builtin::Eoln => (&[], Ty::Boolean),
        // Made only by a helper member (`docs/spec/objects.md` 10.7), never called by name
        Builtin::ToString => (&[("Self", Ty::Error)], Ty::String),
    }
}

/// Display name.
pub fn builtin_name(func: Builtin) -> &'static str {
    match func {
        Builtin::Length => "Length",
        Builtin::Copy => "Copy",
        Builtin::Pos => "Pos",
        Builtin::Ord => "Ord",
        Builtin::Chr => "Chr",
        Builtin::Abs => "Abs",
        Builtin::ParamCount => "ParamCount",
        Builtin::ExceptObject => "ExceptObject",
        Builtin::ParamStr => "ParamStr",
        Builtin::IntToStr | Builtin::UIntToStr => "IntToStr",
        Builtin::StrToInt => "StrToInt",
        Builtin::StrToInt64 => "StrToInt64",
        Builtin::StrToIntDef => "StrToIntDef",
        Builtin::UpperCase => "UpperCase",
        Builtin::LowerCase => "LowerCase",
        Builtin::Trim => "Trim",
        Builtin::GetEnvironmentVariable => "GetEnvironmentVariable",
        Builtin::Default => "Default",
        Builtin::Low => "Low",
        Builtin::High => "High",
        Builtin::Assigned => "Assigned",
        Builtin::IsRefCountedObject => "IsRefCountedObject",
        Builtin::IsSameInstance => "SameInstance",
        Builtin::ObjectClassName => "ObjectClassName",
        Builtin::IsOverridden => "IsOverridden",
        Builtin::SingleToBits => "SingleToBits",
        Builtin::BitsToSingle => "BitsToSingle",
        Builtin::DoubleToBits => "DoubleToBits",
        Builtin::BitsToDouble => "BitsToDouble",
        Builtin::CharClass => "CharClass",
        Builtin::UnicodeCategory => "UnicodeCategory",
        Builtin::CodePointClass => "CodePointClass",
        Builtin::NumericValue => "NumericValue",
        Builtin::ClockNow => "ClockNow",
        Builtin::ClockMono => "ClockMono",
        Builtin::ClockControl => "ClockControl",
        Builtin::ClockSleep => "ClockSleep",
        Builtin::TaskSpawn => "TaskSpawn",
        Builtin::TaskCurrent => "TaskCurrent",
        Builtin::WaitTokenNew => "WaitTokenNew",
        Builtin::WaitTokenWait => "WaitTokenWait",
        Builtin::WaitTokenWaitFor => "WaitTokenWaitFor",
        Builtin::WaitTokenWake => "WaitTokenWake",
        Builtin::TaskYield => "TaskYield",
        Builtin::TaskAlive => "TaskAlive",
        Builtin::TaskRethrowTrace => "TaskRethrowTrace",
        Builtin::ScopePush => "ScopePush",
        Builtin::ScopePop => "ScopePop",
        Builtin::TaskCancel => "TaskCancel",
        Builtin::TaskCheckCanceled => "TaskCheckCanceled",
        Builtin::TaskStat => "TaskStat",
        Builtin::ScopeCancel => "ScopeCancel",
        Builtin::TaskUnretrieved => "TaskUnretrieved",
        Builtin::TaskDump => "TaskDump",
        Builtin::WaitTokenWaitTasks => "WaitTokenWaitTasks",
        Builtin::SelectRandom => "SelectRandom",
        Builtin::WaitTokenSelect => "WaitTokenSelect",
        Builtin::LockOwner => "LockOwner",
        Builtin::WaitTokenWaitLock => "WaitTokenWaitLock",
        Builtin::SharedCreate => "SharedCreate",
        Builtin::SharedValue => "Value",
        Builtin::FrozenId => "FrozenId",
        Builtin::IsolateSpawn => "IsolateSpawn",
        Builtin::IsolateAwait => "IsolateAwait",
        Builtin::IsolateGetResult => "IsolateGetResult",
        Builtin::IsolateRethrowTrace => "IsolateRethrowTrace",
        Builtin::IsolateInfo => "IsolateInfo",
        Builtin::IsolateCancel => "IsolateCancel",
        Builtin::IsolateUnretrieved => "IsolateUnretrieved",
        Builtin::Random => "Random",
        Builtin::RandSeed => "RandSeed",
        Builtin::SetRandSeed => "SetRandSeed",
        Builtin::Randomize => "Randomize",
        Builtin::IsolateName => "IsolateName",
        Builtin::IsolateSetLimit => "IsolateSetLimit",
        Builtin::ProcessSetLimit => "ProcessSetLimit",
        Builtin::ChannelOp => "ChannelOp",
        Builtin::ChannelSend => "ChannelSend",
        Builtin::ChannelTake => "ChannelTake",
        Builtin::ChannelHeld => "ChannelHeld",
        Builtin::PoolSubmit => "PoolSubmit",
        Builtin::PoolAwait => "PoolAwait",
        Builtin::PoolOp => "PoolOp",
        Builtin::PoolTake => "PoolTake",
        Builtin::PoolPut => "PoolPut",
        Builtin::LogThreshold => "LogThreshold",
        Builtin::LogWrite => "LogWrite",
        Builtin::LogScope => "LogScope",
        Builtin::LogEmit => "LogEmit",
        Builtin::LogFormatJson => "LogFormatJson",
        Builtin::TrRegister => "TrRegister",
        Builtin::TrInfo => "TrInfo",
        Builtin::TrSelect => "TrSelect",
        Builtin::TrPlural => "TrPlural",
        Builtin::FrozenFind => "FrozenFind",
        Builtin::FrozenLookup => "FrozenLookup",
        Builtin::IsFrozenKey => "IsFrozenKey",
        Builtin::FullTypeName => "FullTypeName",
        Builtin::AddSuppressed => "AddSuppressed",
        Builtin::LocalOffset => "LocalOffset",
        Builtin::RaiseConvertError => "RaiseConvertError",
        Builtin::BytesCopy => "BytesCopy",
        Builtin::BytesFill => "BytesFill",
        Builtin::ConsoleRead => "ConsoleRead",
        Builtin::ConsoleWrite => "ConsoleWrite",
        Builtin::ConsoleWriteError => "ConsoleWriteError",
        Builtin::TypeInfo => "TypeInfo",
        Builtin::RttiTypeField => "RttiTypeField",
        Builtin::RttiMemberField => "RttiMemberField",
        Builtin::RttiName => "RttiName",
        Builtin::RttiFindType => "RttiFindType",
        Builtin::RttiTypeCount => "RttiTypeCount",
        Builtin::RttiFieldGet => "RttiFieldGet",
        Builtin::ValueMake => "ValueMake",
        Builtin::ValueTest => "ValueTest",
        Builtin::RttiFieldSet => "RttiFieldSet",
        Builtin::RttiClassType => "RttiClassType",
        Builtin::RttiClassOf => "RttiClassOf",
        Builtin::RttiMethodRef => "RttiMethodRef",
        Builtin::RttiPropRef => "RttiPropRef",
        Builtin::RttiBridge => "RttiBridge",
        Builtin::RttiAttrFunc => "RttiAttrFunc",
        Builtin::RttiArgSet => "RttiArgSet",
        Builtin::TypeInfoNumber => "TypeInfoNumber",
        Builtin::TypeInfoOfNumber => "TypeInfoOfNumber",
        Builtin::ValueWrap => "ValueWrap",
        Builtin::ValueIs => "ValueIs",
        Builtin::ValueCast => "ValueCast",
        Builtin::ValueMatch => "ValueMatch",
        Builtin::ValueToString => "ValueToString",
        Builtin::ValueRead => "ValueRead",
        Builtin::ValueReadDouble => "ValueReadDouble",
        Builtin::ValueReadCurrency => "ValueReadCurrency",
        Builtin::ValueReadString => "ValueReadString",
        Builtin::TypeKindOf => "TypeKindOf",
        Builtin::ValueArrayLength => "ValueArrayLength",
        Builtin::ValueArrayType => "ValueArrayType",
        Builtin::ValueArrayBits => "ValueArrayBits",
        Builtin::ValueArrayRef => "ValueArrayRef",
        Builtin::ValueArrayElemType => "ValueArrayElemType",
        Builtin::ValueArrayValue => "ValueArrayValue",
        Builtin::ValueArraySetValue => "ValueArraySetValue",
        Builtin::ValueArraySet => "ValueArraySet",
        Builtin::FormatValues => "Format",
        Builtin::HashFind => "HashFind",
        Builtin::HashLookup => "HashLookup",
        Builtin::HashAppend => "HashAppend",
        Builtin::HashRemove => "HashRemove",
        Builtin::IsPlainKey => "IsPlainKey",
        Builtin::IsPlainOrder => "IsPlainOrder",
        Builtin::HoldsReference => "HoldsReference",
        Builtin::Succ => "Succ",
        Builtin::Pred => "Pred",
        Builtin::Sqrt => "Sqrt",
        Builtin::Sin => "Sin",
        Builtin::Cos => "Cos",
        Builtin::ArcTan => "ArcTan",
        Builtin::Ln => "Ln",
        Builtin::Exp => "Exp",
        Builtin::Int => "Int",
        Builtin::Frac => "Frac",
        Builtin::MathFunc1 => "MathFunc1",
        Builtin::MathFunc2 => "MathFunc2",
        Builtin::DisplayFloat => "DisplayFloat",
        Builtin::HashCombine => "HashCombine",
        Builtin::Sqr => "Sqr",
        Builtin::Pi => "Pi",
        Builtin::SameInstance => "Equals",
        Builtin::InstanceHash => "GetHashCode",
        Builtin::Trunc => "Trunc",
        Builtin::Round => "Round",
        Builtin::FloatToStr => "FloatToStr",
        Builtin::StrToFloat => "StrToFloat",
        Builtin::Odd => "Odd",
        Builtin::UpCase => "UpCase",
        Builtin::SizeOf => "SizeOf",
        Builtin::Concat => "Concat",
        Builtin::Format => "Format",
        Builtin::IntToHex => "IntToHex",
        Builtin::StrToBool => "StrToBool",
        Builtin::BoolToStr => "BoolToStr",
        Builtin::TrimLeft => "TrimLeft",
        Builtin::TrimRight => "TrimRight",
        Builtin::SameText => "SameText",
        Builtin::CompareText => "CompareText",
        Builtin::CompareStr => "CompareStr",
        Builtin::StringReplace => "StringReplace",
        Builtin::StringOfChar => "StringOfChar",
        Builtin::QuotedStr => "QuotedStr",
        Builtin::TryStrToInt => "TryStrToInt",
        Builtin::Supports => "Supports",
        Builtin::AnsiUpperCase => "AnsiUpperCase",
        Builtin::AnsiLowerCase => "AnsiLowerCase",
        Builtin::AnsiSameText => "AnsiSameText",
        Builtin::AnsiCompareText => "AnsiCompareText",
        Builtin::Eof => "Eof",
        Builtin::Eoln => "Eoln",
        Builtin::ToString => "ToString",
    }
}

pub fn proc_name(p: BuiltinProc) -> &'static str {
    match p {
        BuiltinProc::FreeAndNil => "FreeAndNil",
        BuiltinProc::Write => "Write",
        BuiltinProc::WriteLn => "WriteLn",
        BuiltinProc::ReadLn => "ReadLn",
        BuiltinProc::Read => "Read",
        BuiltinProc::Flush => "Flush",
        BuiltinProc::Inc => "Inc",
        BuiltinProc::Dec => "Dec",
        BuiltinProc::Assert => "Assert",
        BuiltinProc::Halt => "Halt",
        BuiltinProc::Exit => "Exit",
        BuiltinProc::Break => "Break",
        BuiltinProc::Continue => "Continue",
        BuiltinProc::SetLength => "SetLength",
        BuiltinProc::Include => "Include",
        BuiltinProc::Exclude => "Exclude",
        BuiltinProc::Insert => "Insert",
        BuiltinProc::Delete => "Delete",
        BuiltinProc::Exchange => "Exchange",
        BuiltinProc::ArrayMoveRange => "ArrayMoveRange",
        BuiltinProc::HashRelink => "HashRelink",
        BuiltinProc::ArraySortRange => "ArraySortRange",
        BuiltinProc::ArrayCopyRange => "ArrayCopyRange",
        BuiltinProc::ArrayFillRange => "ArrayFillRange",
        BuiltinProc::RequestLeakReport => "RequestLeakReport",
        BuiltinProc::Randomize => "Randomize",
        BuiltinProc::FreeIfClass => "FreeIfClass",
        BuiltinProc::CheckDefaultOrder => "CheckDefaultOrder",
        BuiltinProc::CheckClassType => "CheckClassType",
    }
}

/// Whether this is the name of a Delphi unit of threads and their locks (the `notes` variant of
/// E2500; `docs/spec/tasks.md` 7.2).
pub fn is_delphi_threading_unit(lower: &str) -> bool {
    matches!(lower, "system.syncobjs" | "system.threading" | "syncobjs")
}

/// The units that replace a Delphi unit that Puy does not have, and the note saying where its
/// contents are (E3023; `docs/spec/diagnostics.md` 4.7): the HTTP client (`docs/design/http.md`
/// 2.2), the typed JSON conversion (`docs/spec/stdlib/Puy.Json/README.md` 6) and the database
/// access (`docs/design/data.md`).
pub fn moved_delphi_unit(lower: &str) -> Option<(&'static [&'static str], &'static str)> {
    const HTTP: &str = "the HTTP client is in `Puy.Net.HttpClient`, `TURI` and `THttpHeaders` are in `Puy.Net.Http`, and the TLS settings are in `Puy.Net.Tls`";
    match lower {
        "system.net.httpclient" | "system.net.httpclientcomponent" => {
            Some((&["Puy.Net.HttpClient"], HTTP))
        }
        "system.net.urlclient" => Some((&["Puy.Net.HttpClient", "Puy.Net.Http"], HTTP)),
        "rest.json" => Some((
            &["Puy.Json"],
            "typed JSON conversion is `TJson` in `Puy.Json`",
        )),
        "rest.json.types" => Some((
            &["Puy.Serialization"],
            "serialization attributes are in `Puy.Serialization`",
        )),
        "system.json.serializers" => Some((
            &["Puy.Json", "Puy.Serialization"],
            "typed JSON conversion is `TJson` in `Puy.Json`; attributes are in `Puy.Serialization`",
        )),
        "data.db" => Some((&["Puy.Data"], "database access is in `Puy.Data`")),
        _ => None,
    }
}

/// Whether this is the name of a Delphi OS / GUI unit (the `notes` variant of E2500).
pub fn is_delphi_os_unit(lower: &str) -> bool {
    matches!(lower, "windows" | "messages" | "shellapi")
        || [
            "winapi.",
            "vcl.",
            "fmx.",
            "posix.",
            "macapi.",
            "androidapi.",
            "iosapi.",
        ]
        .iter()
        .any(|p| lower.starts_with(p))
}
