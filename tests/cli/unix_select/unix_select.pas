program UnixSelect;

// Exercise the select backend with a filesystem socket, a half-close, and listener cleanup.
uses
  System.SysUtils, System.Classes, System.IOUtils, Puy.Net.Sockets, Puy.OS, Puy.Platform,
  Puy.Tasks;

function ReadAll(Stream: TUnixClient): string;
begin
  Result := '';
  var Buffer: TBytes;
  SetLength(Buffer, 64);
  var Count := Stream.Read(Buffer, Length(Buffer));
  while Count > 0 do
  begin
    Result := Result + TEncoding.UTF8.GetString(Buffer, 0, Count);
    Count := Stream.Read(Buffer, Length(Buffer));
  end;
end;

begin
  Assert(TCapabilities.IOBackend = TIOBackend.Select);
  Randomize;
  var Temp := '';
  var Created := False;
  for var Attempt := 1 to 10 do
  begin
    Temp := TPath.Combine(TPath.GetTempPath, 'puy-unix-select-' + IntToStr(GetProcessId) + '-' +
      IntToStr(Random(1000000000)));
    Created := CreateDir(Temp);
    if Created then
      Break;
  end;
  Assert(Created);
  var Path := TPath.Combine(Temp, 'socket');
  try
    var Listener := TUnixListener.Listen(Path);
    var Server := TTask.Future<string>(
      function: string
      begin
        var Connection := Listener.Accept(10000);
        Result := ReadAll(Connection);
        Connection.WriteText('pong');
        Connection.ShutdownWrite;
      end);
    var Client := TUnixClient.Connect(Path, 10000);
    Client.WriteText('ping');
    Client.ShutdownWrite;
    WriteLn('server got ', Server.Value, ', client got ', ReadAll(Client));
    Client.Close;
    Listener.Close;
    Assert(not FileExists(Path));
  finally
    if FileExists(Path) then
      DeleteFile(Path);
    RemoveDir(Temp);
  end;
end.
