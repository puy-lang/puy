//! An argument that the system has no memory to copy or convert for an extension function is
//! `EOutOfMemory`, not F0003 (`docs/spec/extensions.md` 3; `docs/design/host-interface.md` 3.8),
//! linked in and as a shared library (`docs/spec/c-abi.md` 7). A test of its own, as the global
//! allocator here refuses large blocks as a system without room would. The arrays of numbers of an
//! extension linked in are in `refused_image.rs`.

#![cfg(not(target_family = "wasm"))]

use std::path::Path;
use std::process::Command;

use puy_core::ext::ExtensionSet;

mod small_system;

#[global_allocator]
static ALLOC: small_system::SmallSystem = small_system::SmallSystem;

/// Runs with room for [`ROOM`] large blocks. The values take eleven, and `Fill` the others: there
/// is none for a copy in it. A converted copy takes two at once, the first of which fits where one
/// is given back.
const PROGRAM: &str = "program Refused;
uses System.SysUtils, TestExt.Refused;

const
  Size = 1024 * 1024;

var
  Data: TBytes;
  Ascii, Wide: string;
  Utf8: UTF8String;
  Integers: TArray<Integer>;
  Cardinals: TArray<Cardinal>;
  Int64s: TArray<Int64>;
  Singles: TArray<Single>;
  Doubles: TArray<Double>;
  Flags: TArray<Boolean>;
  Note: TNote;
  Rest: TArray<TBytes>;

procedure Check(const Name: string; const Body: TFunc<Int64>);
begin
  try
    WriteLn(Name, ': ', Body());
  except
    on E: Exception do
      WriteLn(Name, ': ', E.ClassName, ': ', E.Message);
  end;
end;

procedure CheckAll;
begin
  Check('bytes, context', function: Int64 begin Result := BytesWithContext(Data); end);
  Check('bytes, async', function: Int64 begin Result := BytesInAsync(Data); end);
  Check('bytes, owned', function: Int64 begin Result := BytesOwned(Data); end);
  Check('str, context', function: Int64 begin Result := StrWithContext(Ascii); end);
  Check('str, async', function: Int64 begin Result := StrInAsync(Ascii); end);
  Check('str, owned', function: Int64 begin Result := StrOwned(Ascii); end);
  Check('Utf8String', function: Int64 begin Result := Utf8StringOwned(Utf8); end);
  Check('Utf8String, context', function: Int64 begin Result := Utf8StringWithContext(Utf8); end);
  Check('PasStr, context', function: Int64 begin Result := PasStrWithContext(Ascii); end);
  Check('PasStr, async', function: Int64 begin Result := PasStrInAsync(Ascii); end);
  Check('PasString', function: Int64 begin Result := PasStringOwned(Ascii); end);
  Check('wide str', function: Int64 begin Result := StrBorrowed(Wide); end);
  Check('wide str, context', function: Int64 begin Result := StrWithContext(Wide); end);
  Check('wide str, async', function: Int64 begin Result := StrInAsync(Wide); end);
  Check('wide str, owned', function: Int64 begin Result := StrOwned(Wide); end);
  Check('wide PasStr, context', function: Int64 begin Result := PasStrWithContext(Wide); end);
  Check('wide PasStr, async', function: Int64 begin Result := PasStrInAsync(Wide); end);
  Check('wide PasString', function: Int64 begin Result := PasStringOwned(Wide); end);
  Check('integers', function: Int64 begin Result := IntegersWithContext(Integers); end);
  Check('cardinals', function: Int64 begin Result := CardinalsWithContext(Cardinals); end);
  Check('int64s', function: Int64 begin Result := Int64sWithContext(Int64s); end);
  Check('singles', function: Int64 begin Result := SinglesWithContext(Singles); end);
  Check('doubles', function: Int64 begin Result := DoublesWithContext(Doubles); end);
  Check('note', function: Int64 begin Result := NoteSize(Note); end);
  Check('strings', function: Int64 begin Result := StringsSize([Ascii]); end);
  Check('wide strings', function: Int64 begin Result := StringsSize([Wide]); end);
  Check('strings, context', function: Int64 begin Result := StringsSizeWithContext([Wide]); end);
  Check('utf8 strings', function: Int64 begin Result := Utf8StringsSize([Utf8]); end);
  Check('flags', function: Int64 begin Result := FlagsSet(Flags); end);
  Check('rows', function: Int64 begin Result := RowsSize([Doubles]); end);
end;

// Takes the rest of the room
procedure Fill;
begin
  try
    while True do
    begin
      var Block: TBytes;
      SetLength(Block, Size);
      Rest := Rest + [Block];
    end;
  except
    on EOutOfMemory do WriteLn('no room');
  end;
end;

begin
  WriteLn;
  SetLength(Data, 2 * Size);
  Ascii := StringOfChar('a', 2 * Size);
  Wide := StringOfChar(#$3042, Size);
  Utf8 := UTF8String(Ascii);
  SetLength(Integers, Size);
  SetLength(Cardinals, Size);
  SetLength(Int64s, Size);
  SetLength(Singles, Size);
  SetLength(Doubles, Size);
  SetLength(Flags, Size);
  Note.Text := Wide;
  Note.Tag := Utf8;
  Note.Data := Data;
  Fill;
  CheckAll;
  SetLength(Rest, Length(Rest) - 1);
  WriteLn('room for one');
  Check('wide strings', function: Int64 begin Result := StringsSize([Wide]); end);
  Check('flags', function: Int64 begin Result := FlagsSet(Flags); end);
  Check('note', function: Int64 begin Result := NoteSize(Note); end);
  WriteLn('kept: ', Length(Rest));
  Rest := nil;
  CheckAll;
end.
";

const ROOM: usize = 19;

const EXPECTED: &str = "
no room
bytes, context: EOutOfMemory: out of memory
bytes, async: EOutOfMemory: out of memory
bytes, owned: EOutOfMemory: out of memory
str, context: EOutOfMemory: out of memory
str, async: EOutOfMemory: out of memory
str, owned: EOutOfMemory: out of memory
Utf8String: EOutOfMemory: out of memory
Utf8String, context: EOutOfMemory: out of memory
PasStr, context: EOutOfMemory: out of memory
PasStr, async: EOutOfMemory: out of memory
PasString: EOutOfMemory: out of memory
wide str: EOutOfMemory: out of memory
wide str, context: EOutOfMemory: out of memory
wide str, async: EOutOfMemory: out of memory
wide str, owned: EOutOfMemory: out of memory
wide PasStr, context: EOutOfMemory: out of memory
wide PasStr, async: EOutOfMemory: out of memory
wide PasString: EOutOfMemory: out of memory
integers: EOutOfMemory: out of memory
cardinals: EOutOfMemory: out of memory
int64s: EOutOfMemory: out of memory
singles: EOutOfMemory: out of memory
doubles: EOutOfMemory: out of memory
note: EOutOfMemory: out of memory
strings: EOutOfMemory: out of memory
wide strings: EOutOfMemory: out of memory
strings, context: EOutOfMemory: out of memory
utf8 strings: EOutOfMemory: out of memory
flags: EOutOfMemory: out of memory
rows: EOutOfMemory: out of memory
room for one
wide strings: EOutOfMemory: out of memory
flags: EOutOfMemory: out of memory
note: EOutOfMemory: out of memory
kept: 8
bytes, context: 2097152
bytes, async: 2097152
bytes, owned: 2097152
str, context: 2097152
str, async: 2097152
str, owned: 2097152
Utf8String: 2097152
Utf8String, context: 2097152
PasStr, context: 2097152
PasStr, async: 2097152
PasString: 2097152
wide str: 3145728
wide str, context: 3145728
wide str, async: 3145728
wide str, owned: 3145728
wide PasStr, context: 1048576
wide PasStr, async: 1048576
wide PasString: 1048576
integers: 1048576
cardinals: 1048576
int64s: 1048576
singles: 1048576
doubles: 1048576
note: 7340032
strings: 2097152
wide strings: 3145728
strings, context: 1048576
utf8 strings: 2097152
flags: 0
rows: 1048576
";

/// Reads a file of more than one part (1 MiB) with more room each time, through the tasks of the VM
/// that do the operations on files for an extension. The file is in memory, where a read takes one
/// block alone: that of the host takes more at once than the copy given to the extension.
const FILES: &str = "program Refused;
uses System.SysUtils, System.IOUtils, Puy.Testing, TestExt.Files;

function Loaded(Room: Integer): Boolean;
begin
  var Rest: TArray<TBytes> := nil;
  try
    while True do
    begin
      var Block: TBytes;
      SetLength(Block, 1024 * 1024);
      Rest := Rest + [Block];
    end;
  except
    on EOutOfMemory do SetLength(Rest, Length(Rest) - Room);
  end;
  try
    Result := Length(Load('data')) = 3 * 1024 * 1024;
    WriteLn('loaded ', Result);
  except
    on E: Exception do
    begin
      WriteLn(E.ClassName, ': ', E.Message);
      Result := False;
    end;
  end;
end;

begin
  var Data: TBytes;
  SetLength(Data, 3 * 1024 * 1024);
  TFileSystem.Install(TMemoryFileSystem.Create);
  TFile.WriteAllBytes('data', Data);
  Data := nil;
  WriteLn;
  var Room := 0;
  while not Loaded(Room) do
    Inc(Room);
  WriteLn('done');
end.
";

/// Runs the test `name` in a child process (as in `allocator.rs`), since a refusal outside the mark
/// ends the process with F0003: there `run` runs the program, with the variables `env` set. What it
/// wrote.
fn in_a_child(name: &str, env: &[(&str, &Path)], run: impl FnOnce()) -> Option<String> {
    if std::env::var_os("PUY_ALLOC_CASE").is_some() {
        run();
        return None;
    }
    let out = Command::new(std::env::current_exe().expect("test executable"))
        .args([name, "--exact", "--nocapture"])
        .env("PUY_ALLOC_CASE", name)
        .envs(env.iter().copied())
        .output()
        .expect("spawn the test executable");
    let stdout = String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(0), "{stdout}\n{stderr}");
    Some(stdout)
}

/// The extensions of the runtime and those of the tests, `first` in place of the ones they have.
fn extensions(first: &[&'static puy_core::ext::Extension]) -> ExtensionSet {
    let mut set = puy_runtime_native::extensions();
    for e in first {
        set.add(e);
    }
    for e in puy_testsuite::ext::extensions().iter() {
        set.add(e);
    }
    set
}

/// Runs [`PROGRAM`] with `extensions` in a child process that runs the test `name` ([`in_a_child`]).
fn check_arguments(name: &str, env: &[(&str, &Path)], extensions: impl FnOnce() -> ExtensionSet) {
    let run = || small_system::run_extended(PROGRAM, Vec::new(), ROOM, |_| {}, extensions());
    if let Some(stdout) = in_a_child(name, env, run) {
        assert!(stdout.contains(EXPECTED), "{stdout}");
    }
}

/// Runs [`FILES`] with `extensions` in a child process that runs the test `name` ([`in_a_child`]).
fn check_files(name: &str, env: &[(&str, &Path)], extensions: impl FnOnce() -> ExtensionSet) {
    let run = || small_system::run_extended(FILES, Vec::new(), 12, |_| {}, extensions());
    if let Some(stdout) = in_a_child(name, env, run) {
        let refusals = stdout.matches("EOutOfMemory: out of memory\n").count();
        assert!(refusals >= 3, "{stdout}");
        assert!(stdout.contains("loaded TRUE\ndone\n"), "{stdout}");
    }
}

// An argument that is copied or converted for the function raises the exception where the system
// refuses the memory, also when it refuses only the second of two steps, and the same calls work
// once there is room.
#[test]
fn refused_argument_copy_is_out_of_memory() {
    check_arguments("refused_argument_copy_is_out_of_memory", &[], || {
        extensions(&[])
    });
}

// The bytes a file gives an extension are refused as an exception of the operation, whichever of
// the copies there is no room for.
#[test]
fn refused_file_of_an_extension_is_out_of_memory() {
    check_files("refused_file_of_an_extension_is_out_of_memory", &[], || {
        extensions(&[])
    });
}

#[cfg(all(
    any(
        all(target_os = "linux", target_env = "gnu"),
        target_os = "macos",
        windows
    ),
    target_pointer_width = "64"
))]
mod shared_library;

#[cfg(all(
    any(
        all(target_os = "linux", target_env = "gnu"),
        target_os = "macos",
        windows
    ),
    target_pointer_width = "64"
))]
mod shared {
    use std::path::Path;

    use super::{
        check_arguments, check_files, extensions, in_a_child, shared_library, small_system,
    };

    /// Gives a child the library, built once here for all the tests.
    fn library_env() -> [(&'static str, &'static Path); 1] {
        [(shared_library::PATH_VAR, shared_library::path())]
    }

    // The same for the functions of a shared library, whose arguments the runtime and the library
    // copy, each with its own mark of an allocation that may be refused.
    #[test]
    fn refused_argument_copy_of_a_library_is_out_of_memory() {
        check_arguments(
            "shared::refused_argument_copy_of_a_library_is_out_of_memory",
            &library_env(),
            || extensions(shared_library::library()),
        );
    }

    /// Calls a callback whose result the VM copies in the one large block there is room for, then
    /// again with room for one more.
    const RESULT: &str = "program Refused;
uses System.SysUtils, TestExt.Refused;

var
  Wide: string;
  Rest: TBytes;

begin
  Wide := StringOfChar(#$3042, 1024 * 1024);
  SetLength(Rest, 1024 * 1024);
  WriteLn;
  WriteLn(CalledSize(function: string begin Result := Wide; end));
  Rest := nil;
  WriteLn(CalledSize(function: string begin Result := Wide; end));
end.
";

    // What a callback returns is copied by the library too: refused, the function gets the
    // exception, and the call works once there is room.
    #[test]
    fn refused_result_of_a_callback_is_out_of_memory() {
        let run = || {
            let extensions = extensions(shared_library::library());
            small_system::run_extended(RESULT, Vec::new(), 3, |_| {}, extensions);
        };
        let name = "shared::refused_result_of_a_callback_is_out_of_memory";
        if let Some(stdout) = in_a_child(name, &library_env(), run) {
            assert!(stdout.contains("\n-1\n1048576\n"), "{stdout}");
        }
    }

    #[test]
    fn refused_file_of_a_library_is_out_of_memory() {
        check_files(
            "shared::refused_file_of_a_library_is_out_of_memory",
            &library_env(),
            || extensions(shared_library::library()),
        );
    }
}
