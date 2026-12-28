//! Writing an array to a socket or a pipe takes no copy of it, and a copy the system has no memory
//! for is `EOutOfMemory`, not F0003 (`docs/spec/stdlib/Puy.IO/README.md` 2.1;
//! `docs/design/host-interface.md` 3.8, 3.9). A test of its own, as the global allocator here refuses
//! large blocks as a system without room would.

#![cfg(not(target_family = "wasm"))]

use std::path::Path;
use std::process::Command;

mod small_system;

#[global_allocator]
static ALLOC: small_system::SmallSystem = small_system::SmallSystem;

/// Sends `Data`, far more than the OS buffers, through a TCP connection, a Unix domain socket and a
/// pipe, and changes it before the other end reads.
const PROGRAM: &str = "program Refused;
uses System.SysUtils, System.Classes, Puy.IO, Puy.IO.Pipes, Puy.Net.Sockets, Puy.Tasks;

const
  Size = 32 * 1024 * 1024;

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

// Reads Count bytes: the second and the last of them
function Receive(Reader: TIOStream; Count: Integer): string;
begin
  Result := '';
  var Buffer: TBytes;
  SetLength(Buffer, 64 * 1024);
  var At := 0;
  while At < Count do
  begin
    var N := Reader.Read(Buffer, 0, Length(Buffer));
    if N = 0 then
      Exit(Result + ' the end');
    for var I in [1, Count - 1] do
      if (At <= I) and (I < At + N) then
        Result := Result + Format(' %d', [Buffer[I - At]]);
    At := At + N;
  end;
end;

// The number of bytes until the end of the stream
function CountRest(Reader: TIOStream): Integer;
begin
  Result := 0;
  var Buffer: TBytes;
  SetLength(Buffer, 64 * 1024);
  var N := Reader.Read(Buffer, 0, Length(Buffer));
  while N > 0 do
  begin
    Result := Result + N;
    N := Reader.Read(Buffer, 0, Length(Buffer));
  end;
end;

procedure CheckStream(const Name: string; Reader, Writer: TIOStream);
begin
  WriteLn(Name);
  var Data: TBytes;
  SetLength(Data, Size);
  Data[1] := 7;
  Data[Size - 1] := 9;
  var Writing := TTask.Future(procedure begin Writer.WriteBuffer(Data, Size); end);
  Sleep(20);
  Check('change', procedure begin Data[1] := 8; end);
  WriteLn('received', Receive(Reader, Size));
  Writing.Wait;
  Check('change after the write', procedure begin Data[1] := 8; end);
  WriteLn('now ', Data[1]);
  var Rest := TTask.Future<Integer>(function: Integer begin Result := CountRest(Reader); end);
  Check('write a part', procedure begin Writer.WriteBuffer(Data, Size div 2); end);
  Check('write on', procedure begin Writer.WriteBuffer(Data, 2); end);
  Writer.Close;
  WriteLn('then received ', Rest.Value);
end;

procedure CheckSockets;
begin
  var Listener := TTcpListener.Listen(TIPEndPoint.Parse('127.0.0.1:0'));
  var Target := Listener.LocalEndPoint;
  var Client := TTask.Future<TTcpClient>(
    function: TTcpClient begin Result := TTcpClient.Connect(Target); end);
  var Server := Listener.Accept;
  CheckStream('tcp', Server, Client.Value);

  var UnixListener := TUnixListener.Listen(ParamStr(1));
  var UnixClient := TTask.Future<TUnixClient>(
    function: TUnixClient begin Result := TUnixClient.Connect(ParamStr(1)); end);
  var UnixServer := UnixListener.Accept;
  CheckStream('unix', UnixServer, UnixClient.Value);
end;

begin
  WriteLn;
  // Windows takes all of a write to a socket at once, however large
  if TOSVersion.Platform <> TOSVersion.TPlatform.pfWindows then
    CheckSockets;
  var Reader: TPipeReader;
  var Writer: TPipeWriter;
  TPipe.Create(Reader, Writer);
  CheckStream('pipe', Reader, Writer);
end.
";

/// What `PROGRAM` prints when changing the array gives `change`, writing a part of it `part`, and
/// `rest` bytes arrive from then on.
fn expected(change: &str, part: &str, rest: usize) -> String {
    let streams: &[&str] = if cfg!(windows) {
        &["pipe"]
    } else {
        &["tcp", "unix", "pipe"]
    };
    streams
        .iter()
        .map(|name| {
            format!(
                "{name}\nchange: {change}\nreceived 7 9\n\
                 change after the write: no error\nnow 8\nwrite a part: {part}\nwrite on: no error\n\
                 then received {rest}\n"
            )
        })
        .collect()
}

// With room for the array alone, a write of the whole array works, as it reads the array where it
// is; changing the array meanwhile and writing a part of it need a copy, which is refused. The
// refused write has sent nothing, so the stream goes on.
#[test]
fn writing_an_array_to_a_stream_takes_no_copy() {
    check(
        "writing_an_array_to_a_stream_takes_no_copy",
        1,
        &expected(
            "EOutOfMemory: out of memory: the array is being written out, and there is no room to \
             copy it",
            "EOutOfMemory: out of memory",
            2,
        ),
    );
}

// With room for a copy the array can be changed while it is sent, and what arrives is what it held
// when the write began.
#[test]
fn an_array_changed_while_it_is_sent_arrives_unchanged() {
    check(
        "an_array_changed_while_it_is_sent_arrives_unchanged",
        2,
        &expected("no error", "no error", 16 * 1024 * 1024 + 2),
    );
}

/// Runs `PROGRAM` with room for `room` large blocks in a child process that runs the test `name`
/// (a refusal outside the mark ends the process with F0003), and checks what it prints.
fn check(name: &str, room: usize, expected: &str) {
    if let Some(socket) = std::env::var_os("PUY_ALLOC_CASE") {
        let socket = socket.into_string().expect("a UTF-8 path");
        small_system::run(PROGRAM, vec![socket], room);
        return;
    }
    // Short enough for the address of a Unix domain socket, wherever the target directory is
    let socket = std::env::temp_dir().join(format!("puy-{}-{room}.sock", std::process::id()));
    let _ = std::fs::remove_file(&socket);
    let out = run_child(name, &socket);
    let stdout = String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(0), "{stdout}\n{stderr}");
    assert!(stdout.contains(expected), "{stdout}\n{stderr}");
}

fn run_child(name: &str, socket: &Path) -> std::process::Output {
    Command::new(std::env::current_exe().expect("test executable"))
        .args([name, "--exact", "--nocapture"])
        .env("PUY_ALLOC_CASE", socket)
        .output()
        .expect("spawn the test executable")
}
