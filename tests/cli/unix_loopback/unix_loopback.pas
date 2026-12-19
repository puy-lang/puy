program UnixLoopback;

// Exercise the OS socket and its filesystem entry, including cleanup after changing the
// working directory or replacing the socket with an unrelated file.
uses
  System.SysUtils, System.Classes, System.IOUtils, Puy.Net.Sockets, Puy.OS, Puy.Paths,
  Puy.Tasks;

function ReadAll(Stream: TUnixClient): string;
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

function ExchangeConnection(Listener: TUnixListener; const Path: string;
  AcceptFirst: Boolean): string;
begin
  var Client: TUnixClient := nil;
  if not AcceptFirst then
    Client := TUnixClient.Connect(Path, 10000);
  var Server := TTask.Future<string>(
    function: string
    begin
      var Connection := Listener.Accept(10000);
      Result := ReadAll(Connection);
      Connection.WriteText(UpperCase(Result));
      Connection.Close;
    end);
  if AcceptFirst then
  begin
    // Let Accept wait on the empty queue so the next connect must wake it.
    TTask.Yield;
    Client := TUnixClient.Connect(Path, 10000);
  end;
  Client.WriteText('hello');
  Client.ShutdownWrite;
  Result := 'server got ' + Server.Value + ', client got ' + ReadAll(Client);
  Client.Close;
end;

function Exchange(const Path: string): string;
begin
  var Listener := TUnixListener.Listen(Path);
  var Entry: TFilePath := Path;
  Assert(FileExists(Path));
  Assert(Entry.Exists);
  // Accept a connection already in the queue, then wait for another one on the same listener.
  Result := ExchangeConnection(Listener, Path, False);
  Assert(ExchangeConnection(Listener, Path, True) = 'server got hello, client got HELLO');
  Listener.Close;
  Assert(not FileExists(Path));
end;

procedure CheckListenFails(const Path: string; Kind: TIOErrorKind);
begin
  try
    TUnixListener.Listen(Path);
  except
    on E: ESocketError do
    begin
      Assert(E.ErrorKind = Kind, E.Message + ' (' + IntToStr(E.ErrorCode) + ')');
      WriteLn('listen: ', E.ErrorKind);
      Exit;
    end;
  end;
  raise Exception.Create('listen unexpectedly succeeded');
end;

procedure CheckConnectFails(const Path: string; Kind: TIOErrorKind; Report: Boolean = True);
begin
  try
    TUnixClient.Connect(Path, 10000);
  except
    on E: ESocketError do
    begin
      Assert(E.ErrorKind = Kind, E.Message + ' (' + IntToStr(E.ErrorCode) + ')');
      if Report then
        WriteLn('connect: ', E.ErrorKind);
      Exit;
    end;
  end;
  raise Exception.Create('connect unexpectedly succeeded');
end;

procedure DropListener(const Path: string);
begin
  var Listener := TUnixListener.Listen(Path);
  Assert(FileExists(Path));
end;

begin
  var Original := GetCurrentDir;
  Randomize;
  var Temp := '';
  var Created := False;
  for var Attempt := 1 to 10 do
  begin
    Temp := TPath.Combine(TPath.GetTempPath, 'puy-unix-' + IntToStr(GetProcessId) + '-' +
      IntToStr(Random(1000000000)));
    Created := CreateDir(Temp);
    if Created then
      Break;
  end;
  Assert(Created);
  var Path := TPath.Combine(Temp, 'socket');
  var Stale := TPath.Combine(Temp, 'stale');
  try
    WriteLn(Exchange(Path));
    Assert(Exchange(TPath.Combine(Temp, 'ソケット')) = 'server got hello, client got HELLO');
    TFile.WriteAllText(Path, 'original');
    CheckListenFails(Path, TIOErrorKind.ekAddrInUse);
    CheckConnectFails(Path, TIOErrorKind.ekConnectionRefused);
    Assert(TFile.ReadAllText(Path) = 'original');
    Assert(DeleteFile(Path));

    // Moving a socket out from under its listener leaves a stale socket on close.
    var Listener := TUnixListener.Listen(Path);
    Assert(RenameFile(Path, Stale));
    Listener.Close;
    CheckConnectFails(Stale, TIOErrorKind.ekConnectionRefused);
    CheckListenFails(Stale, TIOErrorKind.ekAddrInUse);
    Assert(FileExists(Stale));
    CheckConnectFails(Path, TIOErrorKind.ekNotFound);
    var Missing := TPath.Combine(Temp, 'missing/socket');
    CheckListenFails(Missing, TIOErrorKind.ekNotFound);
    // Check the extra failure without changing the shared expected output.
    CheckConnectFails(Missing, TIOErrorKind.ekNotFound, False);

    Assert(SetCurrentDir(Temp));
    Listener := TUnixListener.Listen('./socket');
    Assert(Listener.Path = './socket');
    Assert(SetCurrentDir(Original));
    Listener.Close;
    Assert(not FileExists(Path));
    WriteLn('relative path removed');

    Listener := TUnixListener.Listen(Path);
    Assert(DeleteFile(Path));
    TFile.WriteAllText(Path, 'replacement');
    Listener.Close;
    Assert(TFile.ReadAllText(Path) = 'replacement');
    Assert(DeleteFile(Path));

    // A new socket at the same path has the same file type but a different identity.
    Listener := TUnixListener.Listen(Path);
    Assert(DeleteFile(Path));
    var Replacement := TUnixListener.Listen(Path);
    Listener.Close;
    Assert(FileExists(Path));
    Replacement.Close;
    Assert(not FileExists(Path));
    WriteLn('replacement kept');

    DropListener(Path);
    Assert(not FileExists(Path));
    WriteLn('last reference removed the socket');
  finally
    SetCurrentDir(Original);
    if FileExists(Path) then
      DeleteFile(Path);
    if FileExists(Stale) then
      DeleteFile(Stale);
    RemoveDir(Temp);
  end;
end.
