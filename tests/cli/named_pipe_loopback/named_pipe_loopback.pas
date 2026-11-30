program NamedPipeLoopback;

// Exercise the OS named pipes (Windows) and Unix domain sockets (Unix) behind TNamedPipe:
// queued and waiting clients, clients that find every instance busy, full names, a name in
// use and the cleanup on close.
uses
  System.SysUtils, System.Classes, System.IOUtils, Puy.IO, Puy.IO.Pipes, Puy.OS, Puy.Platform,
  Puy.Tasks;

function ReadText(Stream: TIOStream; Count: Integer): string;
begin
  var Buffer: TBytes;
  SetLength(Buffer, Count);
  Stream.ReadBuffer(Buffer, Count);
  Result := TEncoding.UTF8.GetString(Buffer);
end;

function ReadRest(Stream: TIOStream): string;
begin
  Result := '';
  var Buffer: TBytes;
  SetLength(Buffer, 1024);
  var Count := Stream.Read(Buffer, Length(Buffer));
  while Count > 0 do
  begin
    Result := Result + TEncoding.UTF8.GetString(Buffer, 0, Count);
    Count := Stream.Read(Buffer, Length(Buffer));
  end;
end;

// Answers each of Count connections with the upper case of its five bytes.
function Serve(Listener: TNamedPipeListener; Count: Integer): ITask;
begin
  Result := TTask.Future(
    procedure
    begin
      for var I := 1 to Count do
      begin
        var Connection := Listener.Accept(10000);
        Connection.WriteText(UpperCase(ReadText(Connection, 5)));
        Connection.Close;
      end;
    end);
end;

function Ask(const Name, Text: string): string;
begin
  var Pipe := TNamedPipe.Connect(Name, 10000);
  Pipe.WriteText(Text);
  Result := ReadRest(Pipe);
end;

procedure CheckFails(const Operation: string; Kind: TIOErrorKind; const Action: TProc);
begin
  try
    Action;
  except
    on E: EInOutError do
    begin
      Assert(E.ErrorKind = Kind, E.Message + ' (' + IntToStr(E.ErrorCode) + ')');
      WriteLn(Operation, ': ', E.ErrorKind);
      Exit;
    end;
  end;
  raise Exception.Create(Operation + ' unexpectedly succeeded');
end;

begin
  var Windows := TOSVersion.Platform = TOSVersion.TPlatform.pfWindows;
  var Name := 'puy-cli-' + IntToStr(GetProcessId);
  var Listener := TNamedPipeListener.Listen(Name);
  if Windows then
    Assert(Listener.Path = '\\.\pipe\' + Name, Listener.Path)
  else
  begin
    Assert(Listener.Path.EndsWith('/puy-pipe-' + Name), Listener.Path);
    Assert(FileExists(Listener.Path));
  end;

  // A client already waiting, then a client that comes while Accept waits.
  var Server := Serve(Listener, 2);
  WriteLn(Ask(Name, 'hello'));
  TTask.Yield;
  Assert(Ask(Name, 'again') = 'AGAIN');
  Server.Wait;

  // Clients that come before any Accept: on Windows all but the first find the instance busy
  // and connect once Accept has made the next one.
  var Answers: TArray<IFuture<string>>;
  SetLength(Answers, 3);
  for var I := 0 to 2 do
  begin
    var Text := 'abcd' + IntToStr(I);
    Answers[I] := TTask.Future<string>(
      function: string
      begin
        Result := Ask(Name, Text);
      end);
  end;
  Sleep(50);
  Server := Serve(Listener, 3);
  for var I := 0 to 2 do
    Assert(Answers[I].Value = 'ABCD' + IntToStr(I), Answers[I].Value);
  Server.Wait;
  WriteLn('queued clients answered');

  CheckFails('listen', TIOErrorKind.ekAddrInUse,
    procedure
    begin
      TNamedPipeListener.Listen(Name);
    end);
  var Path := Listener.Path;
  Listener.Close;
  if not Windows then
    Assert(not FileExists(Path));
  CheckFails('connect', TIOErrorKind.ekNotFound,
    procedure
    begin
      TNamedPipe.Connect(Name, 10000);
    end);

  // A full name: a pipe path on Windows, a socket path on Unix.
  var Full: string;
  if Windows then
    Full := '\\.\pipe\puy-cli-full-' + IntToStr(GetProcessId)
  else
    Full := TPath.Combine(TPath.GetTempPath, 'puy-cli-full-' + IntToStr(GetProcessId));
  Listener := TNamedPipeListener.Listen(Full);
  Assert(Listener.Path = Full);
  Server := Serve(Listener, 1);
  Assert(Ask(Full, 'fully') = 'FULLY');
  Server.Wait;
  Listener.Close;
  WriteLn('full name answered');
end.
