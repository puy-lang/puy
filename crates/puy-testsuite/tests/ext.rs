//! Extension tests that cannot be cases (`docs/spec/extensions.md` 4): binding a module's
//! extensions when the isolate is made (F0007), and the extension sections of a module that no
//! compiler writes.

use puy_core::ext::__private::{FromValue, IntoValue, SliceArg};
use std::sync::Arc;

use puy_core::bytecode::{Module, ext_kind};
use puy_core::driver::{CompileOptions, compile};
use puy_core::ext::{
    Class, Extension, ExtensionSet, Function, Numbers, PasError, Value, fingerprint,
};
use puy_core::ir::lower::declared_extensions;
use puy_core::source::MemorySourceProvider;
use puy_core::vm::{HashSeed, Isolate, IsolateConfig, IsolateError};
use puy_testsuite::ext::TEST_EXT;

const PROGRAM: &str = "program P;\nuses TestExt;\nvar C: TCounter;\nbegin\n  C := TCounter.Create(Add(1, 2));\nend.\n";

/// The module of `src`, compiled with the test extensions.
fn module(src: &str) -> Module {
    let opts = CompileOptions {
        extensions: puy_testsuite::ext::extensions(),
        ..Default::default()
    };
    let mut provider = MemorySourceProvider::new();
    let out = compile("p.pas", src.as_bytes().to_vec(), &mut provider, &opts);
    let errors: Vec<&str> = out.diagnostics.iter().map(|d| d.message.as_str()).collect();
    out.stages
        .module
        .unwrap_or_else(|| panic!("compiled: {errors:?}"))
}

/// Makes an isolate of `module` whose runtime has the extensions `set`.
fn isolate(module: Module, set: ExtensionSet) -> Result<Isolate, IsolateError> {
    let config = IsolateConfig {
        hash_seed: HashSeed::Fixed(0),
        extensions: set,
        ..Default::default()
    };
    Isolate::new(Arc::new(module), puy_host::HostSet::empty(), config)
}

/// The message of the F0007 of making an isolate of [`PROGRAM`] with the extensions `set`.
fn binding_error(set: ExtensionSet) -> String {
    match isolate(module(PROGRAM), set) {
        Err(IsolateError::Extension(m)) => m,
        Err(e) => panic!("not F0007: {e}"),
        Ok(_) => panic!("the isolate was made"),
    }
}

fn leak(ext: Extension) -> &'static Extension {
    Box::leak(Box::new(ext))
}

fn nothing(_: &mut puy_core::ext::CallCtx<'_>) -> Result<Value, PasError> {
    Ok(Value::Nothing)
}

// With the extension of the unit it was compiled with, the isolate is made.
#[test]
fn binds_to_the_extension_it_was_compiled_with() {
    assert!(isolate(module(PROGRAM), puy_testsuite::ext::extensions()).is_ok());
}

// A runtime without the extension unit refuses the module when the isolate is made, not when
// the call runs.
#[test]
fn missing_extension_unit_is_f0007() {
    assert_eq!(
        binding_error(ExtensionSet::new()),
        "extension unit `TestExt` is not in this runtime"
    );
}

// An extension unit whose declarations changed since the compilation (another fingerprint) is
// refused, so that old bytecode never calls functions whose arguments moved.
#[test]
fn changed_extension_unit_is_f0007() {
    let changed = leak(Extension {
        fingerprint: fingerprint("unit TestExt; changed"),
        ..TEST_EXT
    });
    assert_eq!(
        binding_error(ExtensionSet::new().with(changed)),
        "extension unit `TestExt` differs from the one the program was compiled with"
    );
}

// A function or a class of the module that the extension does not register is refused.
#[test]
fn missing_function_or_class_is_f0007() {
    let no_add = leak(Extension {
        functions: Box::leak(Box::new([Function::sync("TCounter.Create", nothing)])),
        ..TEST_EXT
    });
    assert_eq!(
        binding_error(ExtensionSet::new().with(no_add)),
        "extension function `TestExt.Add` is not in this runtime"
    );
    let no_class = leak(Extension {
        classes: Box::leak(Box::new([Class::of::<u8>("TTicket")])),
        ..TEST_EXT
    });
    assert_eq!(
        binding_error(ExtensionSet::new().with(no_class)),
        "extension class `TestExt.TCounter` is not in this runtime"
    );
}

// A class without methods is looked up by name too, though the program does not use it.
#[test]
fn missing_class_without_methods_is_f0007() {
    let classes: Vec<Class> = TEST_EXT
        .classes
        .iter()
        .filter(|c| c.name != "TToken")
        .copied()
        .collect();
    let changed = leak(Extension {
        classes: Box::leak(classes.into_boxed_slice()),
        ..TEST_EXT
    });
    assert_eq!(
        binding_error(ExtensionSet::new().with(changed)),
        "extension class `TestExt.TToken` is not in this runtime"
    );
}

// Of the classes without `native` methods, only the sealed children of `TRefObject` that declare
// nothing are extension classes: the others are ordinary classes the extension does not register.
#[test]
fn only_empty_sealed_classes_are_extension_classes() {
    const SOURCE: &str = "unit Shapes;\n\ninterface\n\ntype\n  \
        TEmpty = class sealed(TRefObject)\n  end;\n  \
        TOpen = class(TRefObject)\n  end;\n  \
        TManual = class sealed(TObject)\n  end;\n  \
        TChild = class sealed(TOpen)\n  end;\n  \
        TField = class sealed(TRefObject)\n  public\n    X: Integer;\n  end;\n  \
        TShared = class sealed(TRefObject)\n  public\n    class var X: Integer;\n  end;\n  \
        IMark = interface\n  end;\n  \
        TMarked = class sealed(TRefObject, IMark)\n  end;\n  \
        TLimits = class sealed(TRefObject)\n  public\n    const Max = 10;\n  end;\n  \
        TTag<T> = class sealed(TRefObject)\n  end;\n  \
        TTags = TTag<Integer>;\n\n\
        implementation\n\nend.\n";
    let extension = leak(Extension {
        unit: "Shapes",
        source: SOURCE,
        fingerprint: fingerprint(SOURCE),
        functions: &[],
        classes: &[],
        capabilities: &[],
    });
    let opts = CompileOptions {
        extensions: ExtensionSet::new().with(extension),
        ..Default::default()
    };
    let program = "program P;\nuses Shapes;\nvar T: TTag<string>;\nbegin\n  T := nil;\nend.\n";
    let mut provider = MemorySourceProvider::new();
    let out = compile("p.pas", program.into(), &mut provider, &opts);
    let errors: Vec<&str> = out
        .diagnostics
        .iter()
        .filter(|d| d.is_error())
        .map(|d| d.message.as_str())
        .collect();
    assert!(errors.is_empty(), "{errors:?}");
    let declared = declared_extensions(&out.stages.hir.expect("analyzed"));
    let classes: Vec<&[String]> = declared.iter().map(|d| d.classes.as_slice()).collect();
    assert_eq!(classes, [["TEmpty"]]);
}

// The extension sections are written to `.puyc` and read back as they were.
#[test]
fn extension_sections_round_trip() {
    let m = module(PROGRAM);
    assert!(!m.exts.is_empty() && !m.ext_units.is_empty());
    let back = Module::decode(
        &m.encode(puy_core::VERSION).expect("a small module"),
        puy_core::VERSION,
    )
    .expect("decodes");
    assert_eq!(back, m);
}

// The verification refuses extension entries that point outside their tables or have kinds the
// VM does not know (`docs/spec/bytecode.md` 3.3).
#[test]
fn verification_refuses_bad_extension_entries() {
    let m = module(PROGRAM);
    type Change = Box<dyn Fn(&mut Module)>;
    let cases: Vec<(&str, Change)> = vec![
        ("unit", Box::new(|m| m.exts[0].unit = 9)),
        (
            "kind",
            Box::new(|m| m.exts[0].params[0] = ext_kind::LAST + 1),
        ),
        (
            "none param",
            Box::new(|m| m.exts[0].params[0] = ext_kind::NONE),
        ),
        (
            "result type",
            Box::new(|m| {
                let e = m.exts.iter_mut().find(|e| e.ret == ext_kind::INT).unwrap();
                e.ret_type = 64;
            }),
        ),
        (
            "signature",
            Box::new(|m| m.exts[0].sigs.push(Default::default())),
        ),
        ("class", Box::new(|m| m.ext_units[0].classes[0].1 = 7)),
    ];
    for (what, change) in cases {
        let mut bad = m.clone();
        change(&mut bad);
        assert!(bad.verify().is_err(), "{what}");
    }
}

/// The module of a program that passes records and arrays to the test extension.
fn shaped_module() -> Module {
    module(
        "program P;\nuses TestExt;\nvar S: TSpan;\nbegin\n  S := ShiftSpan(S, 1);\n  \
         WriteLn(Length(MakeEntries(['x'])));\nend.\n",
    )
}

// The shapes of records and arrays are written to `.puyc` and read back as they were.
#[test]
fn extension_shapes_round_trip() {
    let m = shaped_module();
    assert!(m.exts.iter().any(|e| !e.shapes.is_empty()));
    let back = Module::decode(
        &m.encode(puy_core::VERSION).expect("a small module"),
        puy_core::VERSION,
    )
    .expect("decodes");
    assert_eq!(back, m);
}

// Reading a `.puyc` refuses shapes nested deeper than the compiler makes them, before they
// are verified (the reader of a nested shape takes Rust stack).
#[test]
fn decoding_refuses_shapes_nested_too_deep() {
    use puy_core::bytecode::{ExtShape, FULL_RANGE, MAX_EXT_SHAPE_DEPTH, NONE_INDEX};
    let mut m = shaped_module();
    let mut deep = ExtShape::leaf(ext_kind::INT, NONE_INDEX, FULL_RANGE);
    for _ in 0..MAX_EXT_SHAPE_DEPTH {
        deep = ExtShape {
            kind: ext_kind::ARRAY,
            ty: NONE_INDEX,
            range: FULL_RANGE,
            items: vec![deep],
        };
    }
    m.exts[0].shapes.push(deep);
    let err = Module::decode(
        &m.encode(puy_core::VERSION).expect("a small module"),
        puy_core::VERSION,
    )
    .expect_err("refused")
    .to_string();
    assert!(err.contains("nested too deep"), "{err}");
}

// The verification refuses shapes that do not match the kinds of their entry or the slots of
// their types (`docs/spec/bytecode.md` 3.3): the VM copying a value of a shape reads and writes
// slots as the shape says.
#[test]
fn verification_refuses_bad_extension_shapes() {
    fn shift(m: &mut Module) -> &mut ExtEntry {
        m.exts
            .iter_mut()
            .find(|e| e.name == "ShiftSpan")
            .expect("ShiftSpan")
    }
    /// The shape of `TEntry` in the result of `MakeEntries` (an array of them).
    fn entries(m: &mut Module) -> &mut ExtShape {
        let e = m
            .exts
            .iter_mut()
            .find(|e| e.name == "MakeEntries")
            .expect("MakeEntries");
        &mut e.shapes[1].items[0]
    }
    use puy_core::bytecode::{ExtEntry, ExtShape};
    let m = shaped_module();
    assert!(m.verify().is_ok());
    type Change = Box<dyn Fn(&mut Module)>;
    let cases: Vec<(&str, Change)> = vec![
        (
            "missing shape",
            Box::new(|m| {
                shift(m).shapes.pop();
            }),
        ),
        (
            "extra shape",
            Box::new(|m| {
                let s = shift(m).shapes[0].clone();
                shift(m).shapes.push(s);
            }),
        ),
        (
            "kind of the entry",
            Box::new(|m| {
                shift(m).shapes[0].kind = ext_kind::ARRAY;
            }),
        ),
        (
            "record type",
            Box::new(|m| {
                let ty = entries(m).ty;
                shift(m).shapes[0].ty = ty + 1;
            }),
        ),
        (
            "missing field",
            Box::new(|m| {
                shift(m).shapes[0].items.pop();
            }),
        ),
        (
            "plain field in a reference slot",
            Box::new(|m| {
                entries(m).items[0].kind = ext_kind::INT;
            }),
        ),
        (
            "reference field in a plain slot",
            Box::new(|m| {
                entries(m).items[1].kind = ext_kind::STRING;
                entries(m).items[1].range = puy_core::bytecode::FULL_RANGE;
            }),
        ),
        (
            "object field",
            Box::new(|m| {
                entries(m).items[0].kind = ext_kind::OBJECT;
            }),
        ),
        (
            "bad range",
            Box::new(|m| {
                entries(m).items[3].range = (1, 0);
            }),
        ),
        (
            "bytes type",
            Box::new(|m| {
                let ty = entries(m).ty;
                entries(m).items[7].ty = ty;
            }),
        ),
        (
            "array without element",
            Box::new(|m| {
                entries(m).items[8].items.clear();
            }),
        ),
    ];
    for (what, change) in cases {
        let mut bad = m.clone();
        change(&mut bad);
        assert!(bad.verify().is_err(), "{what}");
    }
}

const BAD_SOURCE: &str = r#"unit BadExt;

interface

type
  TByteFunc = reference to function(B: Byte): Integer;
  TPair = record
    A: Byte;
    B: string;
  end;
  TStrPair = record
    S: string;
    B: Byte;
  end;

function Big: Byte; native;
function StrAsObj(const S: string): TRefObject; native;
procedure RaiseString(const S: string); native;
function CallWide(const F: TByteFunc): Integer; native;
function BigInRecord: TPair; native;
function ShortRecord: TPair; native;
function NotArray: TArray<Integer>; native;
function BigInArray: TArray<TPair>; native;
function ArrayForRecord: TPair; native;
function StrThenBig: TStrPair; native;
function NothingThenBig: TStrPair; native;
function StrThenBigInArray: TArray<TStrPair>; native;
function NothingThenBigInArray: TArray<TStrPair>; native;
function WideNumbers: TArray<Word>; native;
function WideOwnedNumbers: TArray<Word>; native;
function NegativeNumbers: TArray<Word>; native;
function RealNumbers: TArray<Integer>; native;
function NumbersForRecord: TPair; native;
function OtherNumbers(Reals: Boolean): TArray<Double>; native;
function SpareNumbers(Spare: Boolean): TArray<Int64>; native;
function SparePacked(Spare: Boolean): TArray<Integer>; native;
function FirstInteger(const A: TArray<Cardinal>): Integer; native;
function FirstSingle(const A: TArray<Double>): Single; native;
function MakeInteger: TArray<Integer>; native;
function InPlaceInteger(const A: TArray<Integer>): Integer; native;
function MakeCardinal: TArray<Cardinal>; native;
function InPlaceCardinal(const A: TArray<Cardinal>): Integer; native;
function MakeInt64: TArray<Int64>; native;
function InPlaceInt64(const A: TArray<Int64>): Integer; native;
function MakeUInt64: TArray<UInt64>; native;
function InPlaceUInt64(const A: TArray<UInt64>): Integer; native;
function MakeSingle: TArray<Single>; native;
function InPlaceSingle(const A: TArray<Single>): Integer; native;
function MakeDouble: TArray<Double>; native;
function InPlaceDouble(const A: TArray<Double>): Integer; native;

implementation

end.
"#;

fn big(_: &mut puy_core::ext::CallCtx<'_>) -> Result<Value, PasError> {
    Ok(Value::Int(1000))
}

fn str_as_obj(ctx: &mut puy_core::ext::CallCtx<'_>) -> Result<Value, PasError> {
    Ok(Value::from(ctx.reference(0)?))
}

fn raise_string(ctx: &mut puy_core::ext::CallCtx<'_>) -> Result<Value, PasError> {
    Err(PasError::Pascal(ctx.reference(0)?.expect("a string")))
}

fn call_wide(ctx: &mut puy_core::ext::CallCtx<'_>) -> Result<Value, PasError> {
    let f = ctx.func(0)?.expect("a function");
    ctx.call(&f, vec![Value::Int(300)])
}

fn big_in_record(_: &mut puy_core::ext::CallCtx<'_>) -> Result<Value, PasError> {
    Ok(Value::Record(vec![
        Value::Int(1000),
        Value::Str("x".into()),
    ]))
}

fn short_record(_: &mut puy_core::ext::CallCtx<'_>) -> Result<Value, PasError> {
    Ok(Value::Record(vec![Value::Int(1)]))
}

fn not_array(_: &mut puy_core::ext::CallCtx<'_>) -> Result<Value, PasError> {
    Ok(Value::Int(1))
}

fn big_in_array(_: &mut puy_core::ext::CallCtx<'_>) -> Result<Value, PasError> {
    let pair = |a| Value::Record(vec![Value::Int(a), Value::Str("x".into())]);
    Ok(Value::Array(vec![pair(1), pair(256)]))
}

fn array_for_record(_: &mut puy_core::ext::CallCtx<'_>) -> Result<Value, PasError> {
    Ok(Value::Array((0..100_000).map(Value::Int).collect()))
}

fn str_then_big(_: &mut puy_core::ext::CallCtx<'_>) -> Result<Value, PasError> {
    Ok(Value::Record(vec![
        Value::Str("x".into()),
        Value::Int(1000),
    ]))
}

fn nothing_then_big(_: &mut puy_core::ext::CallCtx<'_>) -> Result<Value, PasError> {
    Ok(Value::Record(vec![Value::Nothing, Value::Int(1000)]))
}

fn str_then_big_in_array(_: &mut puy_core::ext::CallCtx<'_>) -> Result<Value, PasError> {
    let first = Value::Record(vec![Value::Str("a".into()), Value::Int(1)]);
    let bad = Value::Record(vec![Value::Str("x".into()), Value::Int(1000)]);
    Ok(Value::Array(vec![first, bad]))
}

fn nothing_then_big_in_array(_: &mut puy_core::ext::CallCtx<'_>) -> Result<Value, PasError> {
    let first = Value::Record(vec![Value::Str("a".into()), Value::Int(1)]);
    let bad = Value::Record(vec![Value::Nothing, Value::Int(1000)]);
    Ok(Value::Array(vec![first, bad]))
}

fn numbers(n: Numbers) -> Result<Value, PasError> {
    Ok(Value::Numbers(Box::new(n)))
}

fn wide_numbers(_: &mut puy_core::ext::CallCtx<'_>) -> Result<Value, PasError> {
    numbers(Numbers::I32(vec![1, 65535, 65536]))
}

fn wide_owned_numbers(_: &mut puy_core::ext::CallCtx<'_>) -> Result<Value, PasError> {
    numbers(Numbers::I64(vec![1, 1 << 40, 65535]))
}

fn negative_numbers(_: &mut puy_core::ext::CallCtx<'_>) -> Result<Value, PasError> {
    numbers(Numbers::I16(vec![0, -1]))
}

fn real_numbers(_: &mut puy_core::ext::CallCtx<'_>) -> Result<Value, PasError> {
    numbers(Numbers::F64(vec![1.5]))
}

fn other_numbers(ctx: &mut puy_core::ext::CallCtx<'_>) -> Result<Value, PasError> {
    numbers(if ctx.boolean(0)? {
        Numbers::F32(vec![0.5, -2.0])
    } else {
        Numbers::U16(vec![7, 65535])
    })
}

fn spare_numbers(ctx: &mut puy_core::ext::CallCtx<'_>) -> Result<Value, PasError> {
    let mut v = Vec::with_capacity(if ctx.boolean(0)? { 4096 } else { 3 });
    v.extend([1, 2, 3]);
    numbers(Numbers::I64(v))
}

fn spare_packed(ctx: &mut puy_core::ext::CallCtx<'_>) -> Result<Value, PasError> {
    let mut v = Vec::with_capacity(if ctx.boolean(0)? { 4096 } else { 3 });
    v.extend([1, 2, 3]);
    numbers(Numbers::I32(v))
}

fn first_integer(ctx: &mut puy_core::ext::CallCtx<'_>) -> Result<Value, PasError> {
    let a: Vec<i32> = puy_core::ext::__private::slice_copy(ctx, 0)?;
    Ok(Value::from(a[0]))
}

fn first_single(ctx: &mut puy_core::ext::CallCtx<'_>) -> Result<Value, PasError> {
    let a: Vec<f32> = puy_core::ext::__private::slice_copy(ctx, 0)?;
    Ok(Value::from(a[0]))
}

thread_local! {
    /// Where the elements [`make`] gave last are.
    static MADE: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// An array of 1, 2 and 3.
fn make<T: From<u8> + IntoValue>(_: &mut puy_core::ext::CallCtx<'_>) -> Result<Value, PasError> {
    let v: Vec<T> = [1, 2, 3].map(T::from).into();
    MADE.set(v.as_ptr().addr());
    Ok(T::vec_into_value(v))
}

/// The number of elements when they are borrowed from the buffer [`make`] gave, else -1.
fn in_place<T: From<u8> + PartialEq + FromValue>(
    ctx: &mut puy_core::ext::CallCtx<'_>,
) -> Result<Value, PasError> {
    let n = match puy_core::ext::__private::slice_arg::<T>(ctx, 0)? {
        SliceArg::Borrowed(s)
            if s.as_ptr().addr() == MADE.get() && *s == [1, 2, 3].map(T::from) =>
        {
            3
        }
        _ => -1,
    };
    Ok(Value::Int(n))
}

/// An extension whose functions break what their declarations say, or tell where arrays are.
static BAD_EXT: Extension = Extension {
    unit: "BadExt",
    source: BAD_SOURCE,
    fingerprint: fingerprint(BAD_SOURCE),
    functions: &[
        Function::sync("Big", big),
        Function::sync("StrAsObj", str_as_obj),
        Function::sync("RaiseString", raise_string),
        Function::sync("CallWide", call_wide),
        Function::sync("BigInRecord", big_in_record),
        Function::sync("ShortRecord", short_record),
        Function::sync("NotArray", not_array),
        Function::sync("BigInArray", big_in_array),
        Function::sync("ArrayForRecord", array_for_record),
        Function::sync("StrThenBig", str_then_big),
        Function::sync("NothingThenBig", nothing_then_big),
        Function::sync("StrThenBigInArray", str_then_big_in_array),
        Function::sync("NothingThenBigInArray", nothing_then_big_in_array),
        Function::sync("WideNumbers", wide_numbers),
        Function::sync("WideOwnedNumbers", wide_owned_numbers),
        Function::sync("NegativeNumbers", negative_numbers),
        Function::sync("RealNumbers", real_numbers),
        Function::sync("NumbersForRecord", real_numbers),
        Function::sync("OtherNumbers", other_numbers),
        Function::sync("SpareNumbers", spare_numbers),
        Function::sync("SparePacked", spare_packed),
        Function::sync("FirstInteger", first_integer),
        Function::sync("FirstSingle", first_single),
        Function::sync("MakeInteger", make::<i32>),
        Function::sync("InPlaceInteger", in_place::<i32>),
        Function::sync("MakeCardinal", make::<u32>),
        Function::sync("InPlaceCardinal", in_place::<u32>),
        Function::sync("MakeInt64", make::<i64>),
        Function::sync("InPlaceInt64", in_place::<i64>),
        Function::sync("MakeUInt64", make::<u64>),
        Function::sync("InPlaceUInt64", in_place::<u64>),
        Function::sync("MakeSingle", make::<f32>),
        Function::sync("InPlaceSingle", in_place::<f32>),
        Function::sync("MakeDouble", make::<f64>),
        Function::sync("InPlaceDouble", in_place::<f64>),
    ],
    classes: &[],
    capabilities: &[],
};

/// How a program using [`BAD_EXT`] ends: the message of its internal error (F0001).
fn fatal_of(body: &str) -> String {
    fatal_and_memory(body).0
}

/// [`fatal_of`], with the bytes the isolate's heap still holds once the run stopped.
fn fatal_and_memory(body: &str) -> (String, usize) {
    use puy_core::vm::RunOutcome;
    let src = format!("program P;\nuses BadExt;\nbegin\n  {body}\nend.\n");
    let opts = CompileOptions {
        extensions: ExtensionSet::new().with(&BAD_EXT),
        ..Default::default()
    };
    let mut provider = MemorySourceProvider::new();
    let out = compile("p.pas", src.into_bytes(), &mut provider, &opts);
    let m = out.stages.module.expect("compiled");
    let mut iso = isolate(m, ExtensionSet::new().with(&BAD_EXT)).expect("isolate");
    iso.start_main(vec!["p".into()]).unwrap();
    loop {
        match iso.run(10_000) {
            RunOutcome::Fatal(e) => return (e.message, iso.memory_used()),
            RunOutcome::Finished(st) => panic!("finished: {st:?}"),
            _ => {}
        }
    }
}

// What an extension gives that its declaration does not allow is an internal error (F0001;
// `docs/spec/extensions.md` 3, 5.3): an ordinal outside the declared type (a result, and an
// argument of a callback), a reference of another kind, and a raised value that is not an
// exception object.
#[test]
fn values_against_the_declaration_are_fatal() {
    assert_eq!(
        fatal_of("WriteLn(Big);"),
        "extension function `Big` gave 1000, outside the range 0..255 of its type"
    );
    assert_eq!(
        fatal_of("WriteLn(CallWide(function(B: Byte): Integer begin Result := B end));"),
        "extension function `a callback` gave 300, outside the range 0..255 of its type"
    );
    assert_eq!(
        fatal_of("WriteLn(StrAsObj('x' + ParamStr(0)) = nil);"),
        "extension function `StrAsObj` gave a value that is not of its declared type"
    );
    assert_eq!(
        fatal_of("RaiseString('x' + ParamStr(0));"),
        "an extension raised a value that is not an exception object"
    );
}

// The fields and elements of a record or an array an extension gives are checked as a result
// is (`docs/spec/extensions.md` 3): an ordinal outside its field's type, a record of another
// number of fields, a value of another kind than the array declared.
#[test]
fn records_and_arrays_against_the_declaration_are_fatal() {
    assert_eq!(
        fatal_of("WriteLn(BigInRecord.A);"),
        "extension function `BigInRecord` gave 1000, outside the range 0..255 of its type"
    );
    assert_eq!(
        fatal_of("WriteLn(ShortRecord.A);"),
        "extension function `ShortRecord` gave a record of 1 fields for one of 2"
    );
    assert_eq!(
        fatal_of("WriteLn(Length(NotArray));"),
        "extension function `NotArray` gave Int(1) for a value of kind `array`"
    );
    assert_eq!(
        fatal_of("WriteLn(Length(BigInArray));"),
        "extension function `BigInArray` gave 256, outside the range 0..255 of its type"
    );
    // A large value is cut short in the message
    assert_eq!(
        fatal_of("WriteLn(ArrayForRecord.A);"),
        "extension function `ArrayForRecord` gave Array([Int(0), Int(1), Int(2), Int(3), Int(4), \
         Int(5), Int(6… for a value of kind `record`"
    );
}

// An array of numbers given as a whole is checked as one given element by element: the first
// element outside the declared type, and elements or a value of another kind.
#[test]
fn numbers_against_the_declaration_are_fatal() {
    for (name, message) in [
        (
            "WideNumbers",
            "gave 65536, outside the range 0..65535 of its type",
        ),
        (
            "WideOwnedNumbers",
            "gave 1099511627776, outside the range 0..65535 of its type",
        ),
        (
            "NegativeNumbers",
            "gave -1, outside the range 0..65535 of its type",
        ),
        ("RealNumbers", "gave Float(1.5) for a value of kind `int`"),
    ] {
        assert_eq!(
            fatal_of(&format!("WriteLn(Length({name}));")),
            format!("extension function `{name}` {message}")
        );
    }
    assert_eq!(
        fatal_of("WriteLn(NumbersForRecord.A);"),
        "extension function `NumbersForRecord` gave F64([1.5]) for a value of kind `record`"
    );
}

// Numbers of another type than the elements', which their type can hold, are converted one by one
// as the elements of a `Value::Array` are.
#[test]
fn numbers_of_another_type_are_converted() {
    // `Big` ends the run after the elements were right
    let body = "if (OtherNumbers(True)[1] = -2) and (OtherNumbers(False)[1] = 65535) then \
                WriteLn(Big) else WriteLn(ShortRecord.A);";
    assert_eq!(
        fatal_of(body),
        "extension function `Big` gave 1000, outside the range 0..255 of its type"
    );
}

// The `Vec` of numbers a function gives becomes the array's block, and a slice of numbers a
// function takes is that block: neither is copied, for each type an array holds as Rust does
// (`docs/spec/extensions.md` 3).
#[test]
fn numbers_are_passed_in_place() {
    for t in ["Integer", "Cardinal", "Int64", "UInt64", "Single", "Double"] {
        let body =
            format!("if InPlace{t}(Make{t}) = 3 then WriteLn(Big) else WriteLn(ShortRecord.A);");
        assert_eq!(
            fatal_of(&body),
            "extension function `Big` gave 1000, outside the range 0..255 of its type",
            "{t}"
        );
    }
}

// The room a buffer has to spare is not kept with the array it becomes, nor counted as used.
#[test]
fn spare_room_of_numbers_is_given_back() {
    for name in ["SpareNumbers", "SparePacked"] {
        let used = |spare| {
            let body = format!("var A := {name}({spare}); if Length(A) = 3 then WriteLn(Big);");
            fatal_and_memory(&body).1
        };
        assert_eq!(used("True"), used("False"), "{name}");
    }
}

// An array argument read as numbers of another type than declared is converted one by one: an
// element that does not fit raises, and is not cut to the lower bits.
#[test]
fn arguments_of_another_type_are_converted() {
    let body = "if (FirstInteger([7]) = 7) and (FirstSingle([1.5]) = 1.5) then \
                try FirstInteger([1, 2147483648]) except WriteLn(Big) end;";
    assert_eq!(
        fatal_of(body),
        "extension function `Big` gave 1000, outside the range 0..255 of its type"
    );
}

// A record or an element an extension gives that fails after a managed field was written lets
// go of that field: the heap holds as much as when the same field had no value (M5-286).
#[test]
fn failing_records_let_go_of_written_fields() {
    let (msg, written) = fatal_and_memory("WriteLn(StrThenBig.B);");
    assert_eq!(
        msg,
        "extension function `StrThenBig` gave 1000, outside the range 0..255 of its type"
    );
    let (_, unwritten) = fatal_and_memory("WriteLn(NothingThenBig.B);");
    assert_eq!(written, unwritten, "record");
    let (msg, written) = fatal_and_memory("WriteLn(Length(StrThenBigInArray));");
    assert_eq!(
        msg,
        "extension function `StrThenBigInArray` gave 1000, outside the range 0..255 of its type"
    );
    let (_, unwritten) = fatal_and_memory("WriteLn(Length(NothingThenBigInArray));");
    assert_eq!(written, unwritten, "array");
}

mod macros {
    include!("../../puy-ext-macros/src/reserved.rs");
}

// The attributes refuse the reserved words as generated names: their list is the lexer's table.
#[test]
fn macro_reserved_words_are_the_lexers() {
    let lexer: Vec<&str> = puy_core::syntax::SyntaxKind::reserved_words().collect();
    assert_eq!(macros::RESERVED_WORDS, lexer.as_slice());
}

// The cancel mode of each suspendable function is recorded in the registration table from its
// attribute (`docs/spec/extensions.md` 7.2), `drop` when none is written: the VM reads it when a
// deadline or a cancellation meets the call (`docs/spec/tasks.md` 5.4).
#[test]
fn cancel_modes_are_recorded_in_the_table() {
    use puy_core::ext::CancelMode;
    for (name, mode) in [
        ("WaitPolls", CancelMode::Drop),
        ("WaitPollsDetached", CancelMode::Detach),
        ("WaitPollsComplete", CancelMode::Complete),
        ("SlowAdd", CancelMode::Drop),
        ("SlowFail", CancelMode::Complete),
    ] {
        let f = TEST_EXT
            .functions
            .iter()
            .find(|f| f.name == name)
            .unwrap_or_else(|| panic!("{name} is in the table"));
        assert_eq!(f.cancel, mode, "{name}");
    }
}

/// A source of random numbers that always fails.
struct FailingRandom;

impl puy_host::Random for FailingRandom {
    fn fill(&mut self, _: &mut [u8]) -> Result<(), puy_host::HostError> {
        Err(puy_host::HostError::new(
            puy_host::HostErrorKind::Other,
            "device gone",
        ))
    }
}

/// Writes standard output into a shared buffer.
struct Stdout(std::rc::Rc<std::cell::RefCell<Vec<u8>>>);

impl puy_host::Console for Stdout {
    fn write(&mut self, _: puy_host::OutStream, bytes: &[u8]) -> puy_host::HostFuture<()> {
        self.0.borrow_mut().extend_from_slice(bytes);
        puy_host::ready(Ok(()))
    }
    fn read(&mut self, _: usize) -> puy_host::HostFuture<Vec<u8>> {
        puy_host::ready(Ok(Vec::new()))
    }
}

/// How the program `src` ends on a host whose source of random numbers is `random`: its fatal
/// error (or `None` when it finished), and what it wrote.
fn run_program(
    src: &str,
    random: Option<Box<dyn puy_host::Random>>,
) -> (Option<puy_core::vm::VmError>, String) {
    use puy_core::vm::RunOutcome;
    let out = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let mut host = puy_host::HostSet::empty();
    host.console = Some(Box::new(Stdout(out.clone())));
    host.random = random;
    let config = IsolateConfig {
        hash_seed: HashSeed::Fixed(0),
        extensions: puy_testsuite::ext::extensions(),
        ..Default::default()
    };
    let mut iso = Isolate::new(Arc::new(module(src)), host, config).expect("isolate");
    iso.start_main(vec!["p".into()]).unwrap();
    let fatal = loop {
        match iso.run(10_000) {
            RunOutcome::Fatal(e) => break Some(e),
            RunOutcome::Finished(_) => break None,
            _ => {}
        }
    };
    let text = String::from_utf8(out.borrow().clone()).expect("UTF-8 output");
    (fatal, text)
}

/// How `body` ends in a program using `TRandom` on a host whose source is `random`.
fn run_with_random(
    body: &str,
    random: Option<Box<dyn puy_host::Random>>,
) -> (Option<puy_core::vm::VmError>, String) {
    let src = format!("program P;\nuses Puy.Random;\nvar R: TRandom;\nbegin\n{body}\nend.\n");
    run_program(&src, random)
}

/// Runs `stmt` inside a `try`/`except` inside a `try`/`finally`, in a program using `TestExt`.
fn run_guarded(stmt: &str) -> (Option<puy_core::vm::VmError>, String) {
    let src = format!(
        "program P;\nuses TestExt;\nvar C: TCounter;\nbegin\n  C := TCounter.Create(2);\n  \
         try\n    try\n      {stmt}\n      WriteLn('after');\n    except\n      \
         WriteLn('caught');\n    end;\n  finally\n    WriteLn('finally');\n  end;\nend.\n"
    );
    run_program(&src, None)
}

// A task started with an argument of another kind than its declaration is a fatal error found by the
// VM: it ends the isolate also when the call goes on after its caller was canceled, where the call's
// own failure is dropped (docs/spec/c-abi.md 6).
#[test]
fn a_wrong_start_after_a_cancel_is_fatal() {
    let src = "program P;\nuses Puy.Tasks, TestExt.Offload;\nbegin\n  \
         var T := TTask.Future(procedure begin\n    \
         SpawnWronglyAfter(function(X: Integer): Integer begin\n      \
         for var I := 1 to 5 do TTask.Yield;\n      Result := X end);\n  end);\n  \
         TTask.Yield;\n  T.Cancel;\n  WriteLn('canceled');\n  T.Wait;\n  \
         WriteLn('not reached');\nend.\n";
    let (fatal, out) = run_program(src, None);
    assert_eq!(out, "canceled\n");
    assert_eq!(
        fatal.expect("a fatal error").message,
        "extension function `a callback` gave Str(\"one\") for a value of kind `int`"
    );
}

/// A console whose writes complete only from the event loop, as a stream of the browser; what is
/// written in place (`Console::write_in_place`) it takes without a wait.
struct LoopConsole(std::rc::Rc<std::cell::RefCell<Vec<u8>>>);

impl puy_host::Console for LoopConsole {
    fn write(&mut self, _: puy_host::OutStream, _: &[u8]) -> puy_host::HostFuture<()> {
        Box::pin(std::future::pending())
    }
    fn write_in_place(&mut self, _: puy_host::OutStream, bytes: &[u8]) -> puy_host::HostFuture<()> {
        self.0.borrow_mut().extend_from_slice(bytes);
        puy_host::ready(Ok(()))
    }
    fn read(&mut self, _: usize) -> puy_host::HostFuture<Vec<u8>> {
        puy_host::ready(Ok(Vec::new()))
    }
}

// A callback from an extension cannot wait (`docs/spec/extensions.md` 5.2): what it writes to
// standard output and standard error is written in place, instead of raising an exception on a
// console whose writes wait.
#[test]
fn callback_writes_in_place() {
    use puy_core::vm::{RunOutcome, StdoutBuffering};
    let src = "program P;\nuses TestExt;\nbegin\n  Apply(function(X: Integer): Integer\n  \
               begin\n    WriteLn('out ', X);\n    WriteLn(ErrOutput, 'err ', X);\n    \
               Result := X;\n  end, 7);\nend.\n";
    let out = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let mut host = puy_host::HostSet::empty();
    host.console = Some(Box::new(LoopConsole(out.clone())));
    let config = IsolateConfig {
        hash_seed: HashSeed::Fixed(0),
        stdout_buffering: StdoutBuffering::None,
        extensions: puy_testsuite::ext::extensions(),
        ..Default::default()
    };
    let mut iso = Isolate::new(Arc::new(module(src)), host, config).expect("isolate");
    iso.start_main(vec!["p".into()]).unwrap();
    let RunOutcome::Finished(status) = iso.run(10_000) else {
        panic!("the program did not end");
    };
    assert_eq!(status.exit_code(), 0);
    let text = String::from_utf8(out.borrow().clone()).expect("UTF-8 output");
    assert_eq!(text, "out 7\nerr 7\n");
}

// A failure of the source of random numbers in `TRandom.Create` ends the isolate with F0001
// (requirements §8.9; `docs/spec/extensions.md` 5.3): no `except` or `finally` runs, and the
// message names the extension function, not an internal error.
#[test]
fn failing_random_source_is_fatal_in_trandom_create() {
    let body = "  try\n    try\n      R := TRandom.Create;\n      WriteLn('created');\n    \
                except\n      WriteLn('caught');\n    end;\n  finally\n    WriteLn('finally');\n  \
                end;";
    let (fatal, out) = run_with_random(body, Some(Box::new(FailingRandom)));
    let fatal = fatal.expect("the run ends with a fatal error");
    assert_eq!(
        fatal.text(),
        "random source failed: device gone (in `Puy.Random.Native.OsSeed`)"
    );
    assert!(!fatal.internal);
    assert_eq!(out, "");
}

// A failure of the source of random numbers when `Random` takes its first seed, or when
// `Randomize` takes a new one, ends the isolate with F0001 (`docs/spec/stdlib/System/Random.md`
// 3): no `except` or `finally` runs, and the message is not an internal error's.
#[test]
fn failing_random_source_is_fatal_in_system_random() {
    for (idx, stmt) in ["WriteLn(Random(10));", "Randomize;", "WriteLn(RandSeed);"]
        .iter()
        .enumerate()
    {
        let src = format!(
            "program P;\nbegin\n  try\n    try\n      {stmt}\n      WriteLn('after');\n    \
             except\n      WriteLn('caught');\n    end;\n  finally\n    WriteLn('finally');\n  \
             end;\nend.\n"
        );
        let (fatal, out) = run_program(&src, Some(Box::new(FailingRandom)));
        let fatal = fatal.unwrap_or_else(|| panic!("{idx}: the run ends with a fatal error"));
        assert_eq!(fatal.text(), "random source failed: device gone", "{idx}");
        assert!(!fatal.internal, "{idx}");
        assert_eq!(out, "", "{idx}");
    }
}

// Without a source, `TRandom.Create` raises `ENotSupportedException`, which the program can
// catch (`docs/spec/stdlib/Puy.Random/README.md` 2): only a failing source is fatal.
#[test]
fn absent_random_source_is_an_exception() {
    let body = "  try\n    R := TRandom.Create;\n  except\n    on E: Exception do \
                WriteLn(E.ClassName, ': ', E.Message);\n  end;";
    let (fatal, out) = run_with_random(body, None);
    assert_eq!(fatal, None);
    assert_eq!(
        out,
        "ENotSupportedException: the source of random numbers is not permitted by the host\n"
    );
}

// An extension's fatal error returned inside a callback reaches the outer extension call and
// ends the isolate as the extension's, not as an internal error (`docs/spec/extensions.md` 5.3):
// its text is carried unchanged from the callback to the run's end.
#[test]
fn extension_fatal_inside_a_callback_ends_the_isolate() {
    let (fatal, out) = run_guarded("C.Each(procedure(X: Integer) begin FatalNow end);");
    let fatal = fatal.expect("the run ends with a fatal error");
    assert_eq!(fatal.text(), "fatal now (in `TestExt.FatalNow`)");
    assert!(!fatal.internal);
    assert_eq!(out, "");
}

// An extension's fatal error that a suspendable function's future returns after waiting comes
// back through the host's poll, and ends the isolate the same way.
#[test]
fn extension_fatal_from_a_waiting_future_ends_the_isolate() {
    let (fatal, out) = run_guarded("FatalLater;");
    let fatal = fatal.expect("the run ends with a fatal error");
    assert_eq!(fatal.text(), "fatal later (in `TestExt.FatalLater`)");
    assert!(!fatal.internal);
    assert_eq!(out, "");
}

// An extension that uses files without `files` in its attribute is told so by a fatal error
// (docs/spec/extensions.md 5.11): the unit that does the operations is not in the program.
#[test]
fn files_without_the_attribute_are_fatal() {
    let src = "program P;\nuses TestExt.FilesUnsaid;\nbegin\n  LoadUnsaid('any');\nend.\n";
    let (fatal, _) = run_program(src, None);
    let fatal = fatal.expect("the run ends with a fatal error");
    assert!(!fatal.internal);
    assert_eq!(
        fatal.text(),
        "the unit of an extension that uses files must say so: `files` in `#[pascal_module]`, or \
         `uses System.FileSystem.Internal` in its declarations (in \
         `TestExt.FilesUnsaid.LoadUnsaid`)"
    );
}
