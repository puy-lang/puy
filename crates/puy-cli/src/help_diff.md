# Differences from Delphi

Write Puy as you would write Delphi, and use this page for what differs. It covers the differences
you are most likely to meet, not all of them. `puy help diff <word>...` shows only the sections
whose heading has every word (`puy help diff Free`), `puy doc <name>` shows the declarations of the
standard library (not every routine of Delphi's units exists), and `puy fix` applies the safe fixes
of the errors.

In the examples, `// error: E0700` marks a line that does not compile and the code of its error,
`// raises: ERangeError` a line that raises an exception, and `// => 42` what a line prints.

## Removed

Using any of these is a compile error.

### `with` statement

Use an inline variable.

```pascal
type
  TPen = class
    Color, Width: Integer;
  end;

var Pen := TPen.Create;
var P := Pen;           // Delphi: with Pen do
P.Color := 1;
P.Width := 2;
Pen.Free;
```

### `goto` and `label`

Use `Break`, `Continue`, `Exit` or an exception.

### `object` types (old style)

Use a record that has methods, or a class.

### `AnsiString`, `ShortString`, `WideString`, `RawByteString`, `AnsiChar`, `PChar`

Use `string` (UTF-16, 1-based) or `UTF8String` for text and `TBytes` for bytes. `TEncoding`
converts between them.

```pascal
uses System.SysUtils;

var B := TEncoding.UTF8.GetBytes('abc');
WriteLn(Length(B));                      // => 3
WriteLn(TEncoding.UTF8.GetString(B));    // => abc
```

### Pointers: `^`, `@`, `New`, `Dispose`, `GetMem`, `PByte`, `TList` of `Pointer`

There are no pointers. Use classes, dynamic arrays, `var` parameters and generic collections
(`TList<T>`). To compare or assign procedural values, write the name without `@`.

```pascal
type
  TGetter = function: Integer;

function Seven: Integer;
begin
  Result := 7;
end;

var F: TGetter := Seven;            // Delphi: @Seven
WriteLn(F = Seven);                 // => TRUE
WriteLn(F());                       // => 7
```

### `Move`, `FillChar`, untyped parameters, `absolute`, variant records

Memory cannot be read as another type. Write `R := Default(TRec)` for `FillChar(R, SizeOf(R), 0)`,
`Copy` for `Move`, and use the conversion functions for the bits of a number. The unit
`Puy.Bytes` converts between a `TBytes` and an array of numbers.

```pascal
uses Puy.Bytes;

var F: Single := 1.5;
WriteLn(F.ToBits);                  // => 1069547520
WriteLn(Single.FromBits(F.ToBits)); // => 1.5
var Values := BytesToCardinals([1, 0, 0, 0, 2, 0, 0, 0]);
WriteLn(Values[1]);                 // => 2
WriteLn(ReadWord([1, 187], 0, TByteOrder.BigEndian)); // => 443
```

### `AssignFile`, `Reset`, `Rewrite`, `CloseFile`, `TextFile`, `file of T`

Use `TFile` (`System.IOUtils`) or a stream. `ReadLn` and `WriteLn` are only for the standard
input and output.

```pascal
uses System.IOUtils;

var Path := TPath.Combine(TPath.GetTempPath, 'puy-help-diff-example.txt');
TFile.WriteAllText(Path, 'one'#10'two'#10);
var Count := 0;
for var Line in TFile.ReadLines(Path) do
  Inc(Count, Length(Line));
WriteLn(Count);                     // => 6
TFile.Delete(Path);
```

### `Variant`, `OleVariant`, COM, `asm`, `library`, `exports`, `external`

There is no replacement for `Variant` as such: use a typed value, `TValue`, or the types of
`System.JSON`. Native code is called through extensions written in Rust.

### `TThread`, `TCriticalSection`, `TMonitor`, `System.Threading`, `threadvar`

Use lightweight tasks (`TTask` in `Puy.Tasks`; they take turns on one core) or isolates
(`TIsolate`, `TParallel` in `Puy.Isolates`; several cores, no shared memory). Global variables
belong to one isolate. Tasks switch only where they wait, so code that does not wait needs no lock.

```pascal
uses Puy.Tasks;

var F := TTask.Future<Integer>(
  function: Integer
  begin
    Result := 6 * 7;
  end);
WriteLn(F.Value);                   // => 42
```

### `Winapi.*`, `Vcl.*`, `FMX.*`, `Data.DB`, FireDAC

There are no units for the API of one OS, nor the GUI and database components of Delphi. For
databases, use `Puy.Data`.

### `TArray<T>.Create(...)`: array constructor

Write `[1, 2]`. See also "Type of an array constructor" below.

```pascal compile-fail
var A := TArray<Integer>.Create(1, 2);   // error: E0700
```

### `class constructor`, `implements`, `Initialize` / `Finalize` / `Assign` of records

Use the `initialization` section of the unit, methods that forward the calls, and a class that
inherits from `TRefObject` (its destructor runs when the last reference is gone).

### Writable typed constants (`{$J+}`), calling `Create` on an instance

Constants never change; use a variable. A constructor is called on a class only (`TFoo.Create`,
`inherited Create`), not on an object.

## Changed in meaning

### `Free`: which classes need it (`TStringList` does, `TStream` does not)

There are two kinds of classes. `puy doc <class>` shows which kind a class is.

- **Freed by you, as in Delphi**: classes that inherit from `TObject`, `TStringList`, `TList<T>`,
  `TDictionary<K, V>`, `TStringBuilder` and the like. Use `try..finally` and `Free`.
- **Freed automatically**: classes that inherit from `TRefObject` or `TInterfacedObject`,
  exceptions, streams (`TFileStream`, `TStringStream`, `TStreamReader`), the JSON classes
  (`TJSONObject`), most classes of `Puy.*`. They are reference counted even in a variable of the
  class type. Calling `Free` or `FreeAndNil` is a compile error: remove
  the call, or assign `nil` to let go of the object early (`puy fix` does it). Streams have
  `Close`.

```pascal
uses System.Classes;

var L := TStringList.Create;
try
  L.Add('x');
  WriteLn(L.Count);                 // => 1
finally
  L.Free;
end;

var S := TMemoryStream.Create;      // no Free
WriteLn(S.Size);                    // => 0
```

```pascal compile-fail
uses System.Classes;

var S := TMemoryStream.Create;
S.Free;                             // error: E3019
```

### `Free` twice, use after `Free`, `nil`, `FreeAndNil`

An access to a freed object always raises an exception. So does calling a method, even a
non-virtual one, on `nil` (except `Free`, which does nothing). `FreeAndNil` works for the classes
you free.

```pascal
uses System.Classes;

var L := TStringList.Create;
L.Free;
L.Add('x');                         // raises: EAccessViolation
```

### `TObjectList<T>` of a reference counted class

The owning containers hold only classes you free. For the others, use `TList<T>`.

### Enumerated values need the type name (`TColor.Red`)

The values are always scoped, as under `{$SCOPEDENUMS ON}`: in `case` labels, in sets, and for the
enumerated types of the standard library (`TReplaceFlag.rfReplaceAll`). `puy fix` adds the names.
`WriteLn` prints the name of a value.

```pascal
uses System.SysUtils;

type
  TColor = (Red, Green, Blue);

var C := TColor.Green;
case C of
  TColor.Red: WriteLn('stop');
  TColor.Green: WriteLn('go');      // => go
end;
WriteLn(C in [TColor.Red, TColor.Blue]);  // => FALSE
WriteLn(C);                         // => Green
WriteLn(StringReplace('a-b-c', '-', '+', [TReplaceFlag.rfReplaceAll]));  // => a+b+c
```

```pascal compile-fail
type
  TColor = (Red, Green, Blue);

var C: TColor := Green;             // error: E0736
```

### Type of an array constructor (`[1, 2]`)

The context decides the type: a variable, parameter or result with a dynamic array type makes it
an array, one with a set type a set. With no such context, as in `var A := [1, 2]`, it does
not compile (E0729), so declare the type.

```pascal
var A: TArray<Integer> := [3, 1, 3];
var S: set of Byte := [3, 1, 3];
WriteLn(Length(A));                 // => 3
WriteLn(3 in S);                    // => TRUE
for var X in ['b', 'a', 'b'] do     // an array: in the order written (Delphi: a set)
  Write(X);
WriteLn;                            // => bab
```

A range does not go in an array, so `for C in ['a'..'z']` does not compile. Write
`for C := 'a' to 'z'`.

### `TBytes`, arrays and records cannot be compared by `=`

Only a comparison of a dynamic array to `nil` compiles. Compare the contents with the
built-in `KeyEquals(A, B)`, or give the record a `class operator Equal` (which then also needs
`function GetHashCode: Int64`; `<>` needs `NotEqual`). For `TBytes`, the unit `Puy.Bytes` also
compares and searches parts of an array (`BytesEqual`, `BytesCompare`, `BytesIndexOf`).

```pascal compile-fail
uses System.SysUtils;

var A: TBytes := [1, 2];
var B: TBytes := [1, 2];
if A = B then                       // error: E0703
  WriteLn('same');
```

```pascal
uses Puy.Bytes, System.SysUtils;

var A: TBytes := [1, 2, 3];
var B: TBytes := [0, 1, 2];
WriteLn(KeyEquals(A, B));                  // => FALSE
WriteLn(BytesEqual(A, 0, B, 1, 2));        // => TRUE
```

### Uninitialized local variables and `Result`

Reading a local variable, `Result` or an `out` parameter before it is assigned is a compile error,
also for `string` and dynamic arrays, which start empty in Delphi. A `var` section of a routine can
give initial values. Assign a record as a whole (`Default(TRec)`) before its fields. Fields of
classes and global variables start as zero. (The top-level variables of a script are local
variables; see "Scripts and inline variables".)

```pascal compile-fail
function Quoted(const Text: string): string;
var
  S: string;
begin
  S := S + '"' + Text + '"';        // error: E2000
  Result := S;
end;
```

```pascal
function Stars(N: Integer): string;
begin
  Result := '';
  for var I := 1 to N do
    Result := Result + '*';
end;

WriteLn(Stars(3));                  // => ***
```

### Reusing the name of a local variable, `Result` or `Exit`

An inline variable in an inner block, or a variable of a nested routine, cannot have the name of a
visible local variable or parameter of the routine around it. Two loops one after the other can
both declare `I`. `Result`, `Exit`, `Break`, `Continue`, `Self`, `True` and `False` cannot be
declared at all.

```pascal compile-fail
procedure P(N: Integer);
begin
  if N > 0 then
  begin
    var N := 1;                     // error: E0701
  end;
end;
```

### Loop variable after a `for` loop

A local loop variable cannot be read after the loop. Copy it to another variable in the body. An
anonymous method that captures the variable of `for var` keeps the value of its own iteration.

```pascal compile-fail
procedure P;
var
  I: Integer;
begin
  for I := 1 to 3 do
    Write(I);
  WriteLn(I);                       // error: E2004
end;
```

### Calling a function recursively: `Next()`

In the body of a function without parameters, its name in an expression needs parentheses to be a
call.

```pascal compile-fail
function Next: Integer;
begin
  Result := Next + 1;               // error: E0704
end;
```

### `uses`: full unit names, letter case, ambiguous names

Write `System.SysUtils`, not `SysUtils`, in the case of the file name. A name that two of the used
units declare must be qualified (Delphi takes the last unit). Units cannot use each other in a
circle, not even from `implementation`. Units that do not depend on each other are initialized in
the order of their names.

```pascal compile-fail
uses SysUtils;                      // error: E2501
```

### Exceptions: `EFoo` objects, `raise`, `finally`

Exceptions are reference counted, so an exception can be kept after the `except` block and
`AcquireExceptionObject` is not needed. `Exception` and the common exception classes need no
`uses`. Only descendants of `Exception` can be raised. `Exit`, `Break` and `Continue` cannot leave
a `finally` block.

```pascal
var Saved: Exception := nil;
try
  raise EArgumentException.Create('bad');
except
  on E: Exception do
    Saved := E;
end;
WriteLn(Saved.Message);             // => bad
```

### `EListError`, `EArgumentOutOfRangeException`: errors of the collections

An index out of range raises `ERangeError`, as for arrays, and a missing key of `TDictionary`
raises `EKeyNotFound` (a descendant of `EListError`). Changing a collection during `for..in`
always raises `EInvalidOperation`.

```pascal
uses System.Generics.Collections;

var L := TList<Integer>.Create;
try
  WriteLn(L[0]);                    // raises: ERangeError
finally
  L.Free;
end;
```

### `TDictionary<K, V>` keeps the order of insertion

`for..in`, `Keys` and `Values` go in the order the keys were added. `TList<T>.Sort` is stable.

### `GetHashCode` returns `Int64`

A class that overrides `Equals` must override `GetHashCode` too, and the reverse. Hash values
change from one process to the next, so do not store them.

### Range and overflow checks: `{$R}`, `{$Q}`, `Byte(X)`

Indexes of arrays and strings are always checked. Overflow and range checks are on in `puy run` and
`puy test` and off in `puy build`. While range checks are on, an explicit conversion that does not
fit raises `ERangeError` instead of truncating. To truncate, use `Truncate` of the integer type to
convert to. Its result does not depend on the checks, nor do those of `ShiftRightArithmetic` (`shr`
that keeps the sign) and `MultiplyHigh` (the upper 64 bits of a product, for `UInt64` and `Int64`).

```pascal
var I := 300;
WriteLn(Byte.Truncate(I));          // => 44
WriteLn((-9).ShiftRightArithmetic(1));  // => -5
WriteLn(UInt64.MultiplyHigh(High(UInt64), 2));  // => 1
WriteLn(Byte(I));                   // raises: ERangeError
```

### Mixing `UInt64` and signed integers

Convert one side explicitly. `NativeInt` is always 64 bits (another name of `Int64`), `Extended` is
`Double`.

```pascal compile-fail
var A: UInt64 := 1;
var B: Int64 := -1;
if A > B then                       // error: E0716
  WriteLn('?');
```

### Typecasts of objects: `TFoo(Obj)`

A cast of a class or interface is checked and raises `EInvalidCast`, like `as`. Integers and objects
cannot be cast to each other (`TObject(Tag)`).

```pascal
type
  TA = class
  end;
  TB = class
  end;

var O: TObject := TA.Create;
WriteLn(TB(O).ClassName);           // raises: EInvalidCast
```

### `Write`, `WriteLn`, `FloatToStr` of floating point values

Without a width they print the shortest digits that read back as the same value, where `Write` of
Delphi prints a fixed 15-digit exponent form. Dividing by zero gives an infinity, not an exception.

```pascal
WriteLn(1.5);                       // => 1.5
WriteLn(0.1 + 0.2);                 // => 0.30000000000000004
WriteLn(1E20);                      // => 1E20
WriteLn(2.5:0:2);                   // => 2.50
```

### `sLineBreak`, `TEncoding.Default`, `DateToStr`, `FormatSettings`: the same on every OS

Line ends are `#10` on Windows too, text files and the console are UTF-8, and the default formats
do not follow the OS (`.` as the decimal separator, dates as `yyyy-mm-dd`).

```pascal
uses System.SysUtils;

WriteLn(Length(sLineBreak));        // => 1
WriteLn(DateToStr(EncodeDate(2026, 10, 31)));  // => 2026-10-31
```

### `ReadLn` of numbers

An empty line, the end of the input, or text after the number raises `EInOutError`. Delphi reads
`0`, or ignores the rest.

### `set of Char` and `CharInSet`

A set of `Char` holds every UTF-16 code unit, so `C in ['a'..'z']` is right for all characters and
gives no warning. `CharInSet` gives the same result: its `TSysCharSet` is `set of Char`, not
`set of AnsiChar`.

```pascal
uses System.SysUtils;

var C := 'Ω';
WriteLn(C in ['a'..'z', 'Ω']);          // => TRUE
WriteLn(CharInSet(C, ['a'..'z', 'Ω'])); // => TRUE
```

### `array of const`: `TValue` instead of `TVarRec`

The caller writes the same. The routine receives an array of `TValue`: there is no `VType`.

```pascal
procedure Show(const Args: array of const);
begin
  for var A in Args do
    if A.IsType<Integer> then
      WriteLn('int ', A.AsInteger)      // => int 1
    else if A.IsType<string> then
      WriteLn('string ', A.AsString);   // => string ab
end;

Show([1, 'ab']);
```

### `var` parameters: aliases raise an exception

While an array element or a field is passed as a `var` or `out` argument, reaching it another way
raises `EAliasError`, or does not compile when it is evident (`P(X, X)`). To swap two elements that
may be the same one, use `Exchange(A, I, J)`.

### Helpers (`record helper for`, `class helper for`) only add

A helper cannot replace a member of the type itself. All visible helpers of a type work at the same
time, and a name that two of them have is an error where it is called.

### `{$IFDEF MSWINDOWS}` and other OS symbols

They are never defined, as one bytecode runs on every target. Ask at run time: `TOSVersion`
(`System.SysUtils`) tells the OS, `TCapabilities` (`Puy.Platform`) what the host can do. `PUY` is
defined, for sources shared by Delphi and Puy. An unknown directive is an error.

```pascal
uses System.SysUtils;

var Shell := 'sh';
if TOSVersion.Platform = TOSVersion.TPlatform.pfWindows then
  Shell := 'cmd';
WriteLn(Shell <> '');               // => TRUE
{$IFDEF PUY}
WriteLn('Puy');                     // => Puy
{$ENDIF}
```

### `Halt` and Ctrl+C run `finally`

`Halt` runs the `finally` blocks on its way out. So does the first Ctrl+C (SIGINT) or SIGTERM to a
program that does not handle signals; a second one, or 3 seconds, ends it at once. The exit code
after an uncaught exception is 1.

### `TInterfacedObject`, `_AddRef`, `QueryInterface`, `[unsafe]`

`TInterfacedObject` is another name of `TRefObject`: references by class and by interface count
alike, so the two can be mixed. A class you free can implement interfaces without `_AddRef`,
`_Release` and `QueryInterface`; its interface references do not keep it alive. Break cycles by
`[weak]`.

### `TRegEx`: no backreferences or lookaround

`\1`, `(?=...)` and `(?<=...)` raise `ERegularExpressionError`. `\w` and `\d` match Unicode.

## Added

### Scripts and inline variables

The `program` line and the `begin..end.` around the main code are optional. `puy run file.pas` runs
a file with no build step. The examples here are such scripts.

The top-level variables of a script are local variables of its main code: routines cannot see them,
and they must be assigned before they are read. For global variables, write `program Name;` and
`begin..end.`, or a unit.

```pascal compile-fail
var Total := 0;

procedure Add(N: Integer);
begin
  Inc(Total, N);                    // error: E0700
end;

Add(1);
```

### Automatic memory management: `TRefObject`

Inherit from `TRefObject` for objects that nobody frees.

```pascal
type
  TNode = class(TRefObject)
    Name: string;
    [weak] Parent: TNode;
    destructor Destroy; override;
  end;

destructor TNode.Destroy;
begin
  WriteLn('gone');
  inherited;
end;

var N := TNode.Create;
N := nil;                           // => gone
```

### Slices: `S[1..3]`

They copy a part of a string, array or `TList<T>`, both ends included. An end can be left out, and
an end out of range is cut off.

```pascal
var S := 'Pascal';
WriteLn(S[1..3]);                   // => Pas
WriteLn(S[4..]);                    // => cal
```

### `case` of strings

```pascal
var Command := 'stop';
case Command of
  'start': WriteLn('starting');
  'stop', 'quit': WriteLn('stopping');  // => stopping
end;
```

### Generic routines outside classes, `Nullable<T>`

```pascal
function First<T>(const A: array of T): T;
begin
  Result := A[0];
end;

WriteLn(First(['a', 'b']));         // => a
var Port := Default(Nullable<Integer>);
WriteLn(Port.GetValueOrDefault(8080));  // => 8080
```

### `uses ... as`: unit aliases

```pascal
uses System.SysUtils as SU;

WriteLn(SU.Format('%d', [42]));     // => 42
```

### JSON of records: `TJson.Serialize<T>`

`TJson` is in `Puy.Json`. The DOM (`TJSONObject`) is in `System.JSON`.

```pascal
uses Puy.Json;

type
  TUser = record
    Name: string;
    Age: Integer;
  end;

var U := TJson.Deserialize<TUser>('{"Name": "Ann", "Age": 30}');
WriteLn(U.Name);                    // => Ann
```

### Tests: `[Test]`, `Assert`, `puy test`

Write procedures marked `[Test]` in `Foo_test.pas`, next to the unit `Foo.pas` (in `src/` of a
package). There is no `[TestFixture]`
class. A failed `Assert` shows the values in its expression.

### `Puy.*` units

What Delphi does not have, or has in another shape, is in the units `Puy.*`: `Puy.Net.HttpClient`,
`Puy.Net.Sockets`, `Puy.Process`, `Puy.Data`, `Puy.CommandLine`, `Puy.Logging`, `Puy.Time` and more.
