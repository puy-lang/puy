//! Writing or reading a file whose data the system has no memory to copy is `EOutOfMemory`, not
//! F0003 (`docs/spec/stdlib/System.Classes/TStream.md` 3; `docs/design/host-interface.md` 3.8).
//! A test of its own, as the global allocator here refuses large blocks as a system without room
//! would.

#![cfg(not(target_family = "wasm"))]

use std::path::{Path, PathBuf};
use std::process::Command;
use std::task::{Context, Poll, Waker};

use puy_host::{HostError, HostErrorKind, HostFuture, OpenOptions, SeekFrom};
use puy_testsuite::memfs::MemHost;
use puy_testsuite::slowfs::SlowFs;

mod small_system;

#[global_allocator]
static ALLOC: small_system::SmallSystem = small_system::SmallSystem;

/// Runs with room for one large block, `Data`. In a range with a deadline the file operations run
/// on a thread (`docs/spec/tasks.md` 3): a write of the whole array reads it where it is, one of a
/// part needs a copy of the part.
const PROGRAM: &str = "program Refused;
uses System.SysUtils, System.Classes, System.IOUtils, Puy.Tasks;

procedure Check(const Name: string; const Body: TProc);
begin
  try
    Body();
    WriteLn(Name, ': no error');
  except
    on E: Exception do
      WriteLn(Name, ': ', E.ClassName, ': ', E.Message);
  end;
end;

procedure CheckAll(const Path: string; const Data: TBytes);
begin
  Check('write', procedure begin TFile.WriteAllBytes(Path, Data); end);
  WriteLn('size: ', TFile.GetSize(Path));
  Check('write a part', procedure
    begin
      var S := TFileStream.Create(Path, fmCreate);
      S.WriteBuffer(Data, 1024 * 1024, 3);
      S.Close;
    end);
  WriteLn('written: ', TFile.ReadAllText(Path));
  Check('read', procedure
    begin
      var S := TFileStream.Create(ParamStr(1), fmOpenRead);
      var Buffer := Data;
      S.Read(Buffer, 0, Length(Buffer));
    end);
end;

begin
  WriteLn;
  var Data: TBytes;
  SetLength(Data, 2 * 1024 * 1024);
  for var I := 0 to 2 do
    Data[1024 * 1024 + I] := Ord('a') + I;
  WriteLn('done at once');
  CheckAll(ParamStr(2), Data);
  WriteLn('done on a thread');
  TTask.WithTimeout(600000, procedure begin CheckAll(ParamStr(2), Data); end);
  Check('write moved', procedure
    begin
      TTask.WithTimeout(600000, procedure
        begin
          var S := TFileStream.Create(ParamStr(2), fmCreate);
          WriteLn('moved: ', S.WriteMoved(Data), ', left ', Length(Data));
          WriteLn('size: ', S.Size);
        end);
    end);
end.
";

const EXPECTED: &str = "
done at once
write: no error
size: 2097152
write a part: no error
written: abc
read: EOutOfMemory: out of memory
done on a thread
write: no error
size: 2097152
write a part: no error
written: abc
read: EOutOfMemory: out of memory
moved: TRUE, left 0
size: 2097152
write moved: no error
";

// A write needs no memory for a whole array, done at once or on a thread, and only that of the part
// for a part; a read without room for what it gives raises the exception. In a child process (as
// in `allocator.rs`), since a refusal outside the mark ends the process with F0003.
#[test]
fn refused_file_data_is_out_of_memory() {
    if let Some(dir) = std::env::var_os("PUY_ALLOC_CASE") {
        let paths = vec![path_in(&dir, "input.bin"), path_in(&dir, "output.bin")];
        small_system::run(PROGRAM, paths, 1);
        return;
    }
    let dir = work_dir("refused_file");
    std::fs::write(dir.join("input.bin"), vec![0; 2 * small_system::LARGE]).expect("the input");
    expect_in_child("refused_file_data_is_out_of_memory", &dir, EXPECTED);
}

/// Runs with room for one large block, `Data`, on files whose writes wait until a directory is
/// created (`slowfs`).
const CHANGED: &str = "program Changed;
uses System.SysUtils, System.Classes, System.IOUtils, Puy.Tasks;

procedure Check(const Name: string; const Data: TBytes; const Body: TProc);
begin
  try
    Body();
    Write(Name, ': no error');
  except
    on E: Exception do
      Write(Name, ': ', E.ClassName, ': ', E.Message);
  end;
  WriteLn('; ', Length(Data), ' ', Data[0], ' ', Data[1]);
end;

begin
  WriteLn;
  var Data: TBytes;
  SetLength(Data, 2 * 1024 * 1024);
  Data[1] := 7;
  var Writing := TTask.Future(procedure begin TFile.WriteAllBytes(ParamStr(1), Data); end);
  Sleep(1);
  Check('element', Data, procedure begin Data[0] := 1; end);
  Check('append', Data, procedure begin Insert(1, Data, Length(Data)); end);
  Check('grow', Data, procedure begin SetLength(Data, Length(Data) + 1); end);
  TDirectory.CreateDirectory(ParamStr(2));
  Writing.Wait;
  Check('after the write', Data, procedure begin Data[0] := 1; end);
  WriteLn('size: ', TFile.GetSize(ParamStr(1)));
  try
    TTask.WithTimeout(10, procedure begin TFile.WriteAllBytes(ParamStr(1), Data); end,
      [TTimeoutOption.AbandonBlocking]);
  except
    on ETimeoutError do WriteLn('left');
  end;
  try
    SetLength(Data, Length(Data) + 1);
  except
    on E: EOutOfMemory do WriteLn('grow the only reference: ', E.Message);
  end;
  TDirectory.CreateDirectory(ParamStr(3));
  Sleep(1);
  var S := TFileStream.Create(ParamStr(1), fmOpenRead);
  var Start: TBytes;
  SetLength(Start, 2);
  S.ReadBuffer(Start, 2);
  WriteLn('written: ', Start[0], ' ', Start[1]);
end.
";

const CHANGED_EXPECTED: &str = "
element: EOutOfMemory: out of memory: the array is being written out, and there is no room to copy \
it; 2097152 0 7
append: EOutOfMemory: out of memory; 2097152 0 7
grow: EOutOfMemory: out of memory; 2097152 0 7
after the write: no error; 2097152 1 7
size: 2097152
left
grow the only reference: out of memory: the array is being written out, and there is no room \
to copy it
written: 1 7
";

// Writing an array that a write to a file still reads takes a copy of it: without room for one the
// exception comes from the line that changes the array, which stays as it was, as does what is
// written; when the write has ended, the same change needs no memory.
#[test]
fn refused_copy_of_an_array_being_written_is_out_of_memory() {
    if let Some(dir) = std::env::var_os("PUY_ALLOC_CASE") {
        small_system::run_with(
            CHANGED,
            vec![
                path_in(&dir, "output.bin"),
                path_in(&dir, "gate"),
                path_in(&dir, "gate2"),
            ],
            1,
            |host| {
                let fs = host.fs.take().expect("the native host has files");
                host.fs = Some(Box::new(SlowFs::new(fs, host.inline.clone())));
            },
        );
        return;
    }
    expect_in_child(
        "refused_copy_of_an_array_being_written_is_out_of_memory",
        &work_dir("refused_copy"),
        CHANGED_EXPECTED,
    );
}

/// Runs with room for two large blocks, `Data` and the contents of the file in memory: none for a
/// copy of what is read or for longer contents.
const IN_MEMORY: &str = "program InMemory;
uses System.SysUtils, System.Classes, System.IOUtils;

procedure Check(const Name: string; const S: TStream; const Body: TProc);
begin
  try
    Body();
    Write(Name, ': no error');
  except
    on E: Exception do
      Write(Name, ': ', E.ClassName, ': ', E.Message);
  end;
  WriteLn('; at ', S.Position, ' of ', S.Size);
end;

begin
  WriteLn;
  var Data: TBytes;
  SetLength(Data, 2 * 1024 * 1024);
  Data[0] := Ord('a');
  Data[1] := Ord('b');
  Data[High(Data)] := Ord('z');
  TFile.WriteAllBytes('a.bin', Data);
  var S := TFileStream.Create('a.bin', fmOpenReadWrite);
  S.Position := 1;
  Check('read', S, procedure begin S.Read(Data, 0, Length(Data) - 1); end);
  Check('write across the end', S, procedure
    begin
      S.Position := S.Size - 1;
      S.WriteBuffer(Data, 0, 2);
    end);
  Check('grow', S, procedure begin S.Size := S.Size + 1; end);
  var Part: TBytes;
  SetLength(Part, 1);
  Check('read a part', S, procedure begin S.ReadBuffer(Part, 1); end);
  WriteLn('last: ', Part[0]);
  S.Position := 0;
  Check('read the start', S, procedure begin S.ReadBuffer(Part, 1); end);
  WriteLn('first: ', Part[0]);
end.
";

const IN_MEMORY_EXPECTED: &str = "
read: EOutOfMemory: out of memory; at 1 of 2097152
write across the end: EOutOfMemory: out of memory; at 2097151 of 2097152
grow: EOutOfMemory: out of memory; at 2097151 of 2097152
read a part: no error; at 2097152 of 2097152
last: 122
read the start: no error; at 1 of 2097152
first: 97
";

// A file in memory has no room for a copy of what is read or for longer contents: the exception,
// after which the contents and the position are those of before.
#[test]
fn refused_memory_file_data_is_out_of_memory() {
    if std::env::var_os("PUY_ALLOC_CASE").is_some() {
        small_system::run_with(IN_MEMORY, Vec::new(), 2, |host| {
            host.fs = Some(MemHost::new().fs());
        });
        return;
    }
    expect_in_child(
        "refused_memory_file_data_is_out_of_memory",
        &work_dir("refused_memory"),
        IN_MEMORY_EXPECTED,
    );
}

// A refused write to a file in memory opened with `append`, which no Pascal file does, leaves the
// position where it was, not at the end.
#[test]
fn refused_append_keeps_the_position() {
    if std::env::var_os("PUY_ALLOC_CASE").is_some() {
        let mut fs = MemHost::new().fs();
        let options = OpenOptions {
            append: true,
            create: true,
            ..OpenOptions::default()
        };
        let mut file = now(fs.open("a.bin", options)).expect("a new file");
        now(file.write(b"abc")).expect("room for a small file");
        now(file.seek(SeekFrom::Start(1))).expect("a position in the file");
        let data = vec![0; small_system::LARGE];
        let refused = small_system::with_room(0, || now(file.write(&data)));
        assert_eq!(refused.map_err(|e| e.kind), Err(HostErrorKind::OutOfMemory));
        assert_eq!(now(file.seek(SeekFrom::Current(0))).ok(), Some(1));
        assert_eq!(now(file.metadata()).expect("an open file").len, 3);
        println!("append: kept");
        return;
    }
    expect_in_child(
        "refused_append_keeps_the_position",
        &work_dir("refused_append"),
        "append: kept",
    );
}

/// The result of an operation of a file system in memory, which completes at once.
fn now<T>(mut f: HostFuture<T>) -> Result<T, HostError> {
    match f.as_mut().poll(&mut Context::from_waker(Waker::noop())) {
        Poll::Ready(r) => r,
        Poll::Pending => panic!("a file system in memory completes at once"),
    }
}

/// The path of the file `name` in `dir`, as an argument of a program.
fn path_in(dir: &std::ffi::OsStr, name: &str) -> String {
    let path = Path::new(dir).join(name);
    path.to_str().expect("a UTF-8 path").to_string()
}

/// An empty directory for the test `name`.
fn work_dir(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("a directory for the test");
    dir
}

/// Runs the test `name` of this executable in a child process with the files in `dir`, and checks
/// that it succeeds and prints `expected`.
fn expect_in_child(name: &str, dir: &Path, expected: &str) {
    let out = Command::new(std::env::current_exe().expect("test executable"))
        .args([name, "--exact", "--nocapture"])
        .env("PUY_ALLOC_CASE", dir)
        .output()
        .expect("spawn the test executable");
    let stdout = String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(0), "{stdout}\n{stderr}");
    assert!(stdout.contains(expected), "{stdout}\n{stderr}");
}
