program Main;

// TCommand.PassListener and TTcpListener.PassedListeners
// (docs/spec/stdlib/Puy.Net.Sockets/README.md 5.7): two children accept on the listener the
// parent made, one connection each, while the parent keeps its own. A child takes the
// listeners once, and its own child gets none. Passing nil or a closed listener fails.

uses
  Puy.Net.Sockets,
  Puy.Process,
  System.Classes,
  System.Generics.Collections,
  System.SysUtils;

// Everything the peer writes until it closes.
function ReadAll(const Client: TTcpClient): string;
begin
  // A child that cannot take the listener fails the case instead of hanging it.
  Client.ReadTimeout := 20000;
  var Bytes: TBytes := nil;
  var Buffer: TBytes;
  SetLength(Buffer, 256);
  repeat
    var Count := Client.Read(Buffer, 0, Length(Buffer));
    if Count = 0 then
      Break;
    Bytes := Bytes + Copy(Buffer, 0, Count);
  until False;
  Result := TEncoding.UTF8.GetString(Bytes);
end;

procedure RunChild(const Name: string; Port: Integer);
begin
  var Listeners := TTcpListener.PassedListeners;
  WriteLn(
    Name,
    ': passed ',
    Length(Listeners),
    ', again ',
    Length(TTcpListener.PassedListeners)
  );
  WriteLn(Name, ': same port ', Listeners[0].LocalEndPoint.Port = Port);
  // A child of this child sees no listener.
  Write(TCommand.CreateSelf.Arg('grandchild').Output.StdoutText);
  var Client := Listeners[0].Accept(20000);
  var Reply := TEncoding.UTF8.GetBytes('hello from ' + Name);
  Client.Write(Reply, 0, Length(Reply));
  Client.Close;
end;

begin
  if ParamStr(1) = 'grandchild' then
  begin
    WriteLn('  grandchild: passed ', Length(TTcpListener.PassedListeners));
    Exit;
  end;
  if ParamStr(1) = 'child' then
  begin
    RunChild(ParamStr(2), StrToInt(ParamStr(3)));
    Exit;
  end;

  WriteLn('parent: passed ', Length(TTcpListener.PassedListeners));
  var Listener := TTcpListener.Listen(TIPEndPoint.Create(TIPAddress.Loopback, 0));
  var Port := Listener.LocalEndPoint.Port;
  var Children: TArray<TChildProcess> := nil;
  var Names: TArray<string> := ['child 1', 'child 2'];
  for var Name in Names do
  begin
    var Command := TCommand.CreateSelf.Args(['child', Name, IntToStr(Port)]);
    Command.PassListener(Listener).Stdout(TStdio.Pipe);
    Children := Children + [Command.Spawn];
  end;

  var Replies := TList<string>.Create;
  for var I := 1 to 2 do
    Replies.Add(ReadAll(TTcpClient.Connect(TIPEndPoint.Create(TIPAddress.Loopback, Port))));
  Replies.Sort;
  for var Reply in Replies do
    WriteLn(Reply);
  for var Child in Children do
  begin
    var Output := Child.Communicate;
    Write(Output.StdoutText);
    WriteLn('exit: ', Output.Status.ToString);
  end;

  // The parent still listens.
  var Client := TTcpClient.Connect(TIPEndPoint.Create(TIPAddress.Loopback, Port));
  var Accepted := Listener.Accept;
  WriteLn('parent accepts: ', Accepted.RemoteEndPoint = Client.LocalEndPoint);

  try
    TCommand.CreateSelf.PassListener(nil);
  except
    on E: EArgumentException do
      WriteLn(E.ClassName, ': ', E.Message);
  end;
  Listener.Close;
  try
    TCommand.CreateSelf.Arg('grandchild').PassListener(Listener).Spawn;
  except
    on E: EInOutError do
      WriteLn(E.ClassName, ': ', E.Message);
  end;
end.
