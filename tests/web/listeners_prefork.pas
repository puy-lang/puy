program ListenersPrefork;

// A small prefork without TSupervisor: children accept on the listener the parent made and passed
// (docs/spec/web.md 4.12, 6.2). A connection that came before the listener was passed reaches a
// child, a child passes the listener on, the listener outlives the parent's own while a child has
// it, and its port is free once nobody does.

uses
  Puy.Net.Sockets,
  Puy.Process,
  Puy.Tasks,
  System.Classes,
  System.Generics.Collections,
  System.SysUtils;

function ReadAll(const Client: TTcpClient): string;
begin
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

procedure Say(const Client: TTcpClient; const Text: string);
begin
  var Bytes := TEncoding.UTF8.GetBytes(Text);
  Client.Write(Bytes, 0, Length(Bytes));
end;

// Answers Count connections with what they said, one after the other.
procedure Serve(const Listener: TTcpListener; const Name: string; Count: Integer);
begin
  for var I := 1 to Count do
  begin
    var Client := Listener.Accept(20000);
    var Asked := ReadAll(Client);
    try
      Say(Client, Name + ' got ' + Asked);
    except
      on E: ESocketError do
        WriteLn(Name, ': ', E.ErrorKind);
    end;
    Client.Close;
  end;
end;

function Ask(const Client: TTcpClient; const Text: string): string;
begin
  Say(Client, Text);
  Client.ShutdownWrite;
  Result := ReadAll(Client);
end;

function Server(const Args: TArray<string>; const Listener: TTcpListener): TCommand;
begin
  Result := TCommand.CreateSelf.Args(Args).PassListener(Listener);
end;

// Accepts on a listener that closes meanwhile, and answers what came before it did.
procedure AcceptAndClose(const Listener: TTcpListener; Delay: Integer);
begin
  var Accepting := TTask.Future(
    procedure
    begin
      try
        var Client := Listener.Accept;
        Say(Client, 'answered');
        Client.Close;
      except
        // The listener closed
        on E: EInOutError do
          Exit;
      end;
    end
  );
  Sleep(Delay);
  Listener.Close;
  Accepting.Wait;
end;

// A child closes the listeners it was passed while connections are on their way to it: each is
// answered all the same, there or here.
procedure CloseWhileTheyCome(const Listener: TTcpListener);
const
  Passed = 40;
  Clients = 80;
begin
  var Command := TCommand.CreateSelf.Arg('close');
  for var I := 1 to Passed do
    Command.PassListener(Listener);
  var Child := Command.Stdout(TStdio.Pipe).Spawn;
  var Ready: TBytes;
  SetLength(Ready, 1);
  Child.Stdout.Read(Ready, 0, 1);
  var Replies: TArray<IFuture<string>> := nil;
  for var I := 1 to Clients do
  begin
    Replies := Replies + [
      TTask.Future<string>(
        function: string
        begin
          Result := ReadAll(TTcpClient.Connect(Listener.LocalEndPoint));
        end
      )
    ];
    if I mod 2 = 0 then
      Sleep(1);
  end;
  Child.Wait;
  var Rest := TTask.Future(
    procedure
    begin
      while True do
      begin
        var Client := Listener.Accept;
        Say(Client, 'answered');
        Client.Close;
      end;
    end
  );
  var Answered := 0;
  for var Reply in Replies do
    if Reply.Value = 'answered' then
      Inc(Answered);
  Rest.Cancel;
  WriteLn('answered: ', Answered, ' of ', Clients);
end;

procedure RunParent;
begin
  WriteLn('parent: passed ', Length(TTcpListener.PassedListeners));
  var Listener := TTcpListener.Listen(TIPEndPoint.Create(TIPAddress.Loopback, 0));
  var At := Listener.LocalEndPoint;

  // Both ends of this one are in the parent until the listener is passed
  var Early := TTcpClient.Connect(At);
  Say(Early, 'the early ');
  var Gone := TTcpClient.Connect(At);
  Gone.Close;
  var Name := TTask.Future<string>(
    function: string
    begin
      Result := ReadAll(Early);
    end
  );
  Sleep(0);

  var One := Server(['serve', 'one', '2'], Listener).Spawn;
  Say(Early, 'one');
  Early.ShutdownWrite;
  WriteLn(Name.Value);
  WriteLn('one: ', One.Wait.ToString);

  // Each of two children takes one connection
  var Children: TArray<TChildProcess> := nil;
  var Names: TArray<string> := ['two', 'three'];
  for var Child in Names do
    Children := Children + [Server(['serve', Child, '1'], Listener).Spawn];
  var Replies := TList<string>.Create;
  for var I := 1 to 2 do
    Replies.Add(Ask(TTcpClient.Connect(At), 'hello'));
  Replies.Sort;
  for var Reply in Replies do
    WriteLn(Reply);
  for var Child in Children do
    WriteLn(Child.Wait.ToString);

  // A child that gives an accept up does not lose the connection that comes
  var Idle := Server(['idle'], Listener).Stdout(TStdio.Pipe).Spawn;
  var Ready: TBytes;
  SetLength(Ready, 1);
  Idle.Stdout.Read(Ready, 0, 1);
  var Waiting := TTcpClient.Connect(At);
  Say(Waiting, 'to the parent');
  Waiting.ShutdownWrite;
  Serve(Listener, 'the parent', 1);
  WriteLn(ReadAll(Waiting));
  Idle.Kill;
  Idle.Wait;

  CloseWhileTheyCome(Listener);

  // The child holds the listener after the parent closed its own, and passes it on
  var Last := Server(['relay'], Listener).Stdout(TStdio.Pipe).Spawn;
  Last.Stdout.Read(Ready, 0, 1);
  Listener.Close;
  WriteLn(Ask(TTcpClient.Connect(At), 'after the close'));
  try
    TTcpListener.Listen(At);
  except
    on E: ESocketError do
      WriteLn('listen again: ', E.ErrorKind);
  end;
  WriteLn(Ask(TTcpClient.Connect(At), 'the last'));
  WriteLn('relay: ', Last.Wait.ToString);
  try
    TTcpClient.Connect(At);
  except
    on E: ESocketError do
      WriteLn('connect: ', E.ErrorKind);
  end;
  var Again := TTcpListener.Listen(At);
  WriteLn('free again: ', Again.LocalEndPoint = At);
end;

begin
  if ParamCount = 0 then
  begin
    RunParent;
    Exit;
  end;
  var Listeners := TTcpListener.PassedListeners;
  if ParamStr(1) = 'serve' then
  begin
    if (Length(Listeners) <> 1) or (Length(TTcpListener.PassedListeners) <> 0) then
      WriteLn('wrong listeners');
    Serve(Listeners[0], ParamStr(2), StrToInt(ParamStr(3)));
  end
  else if ParamStr(1) = 'close' then
  begin
    Write('.');
    Flush(Output);
    // Closed before the connection asked for can come, or about when it does
    for var I := 0 to High(Listeners) do
      AcceptAndClose(Listeners[I], I mod 2);
    // What was on its way is back with the parent before this ends
    Sleep(50);
  end
  else if ParamStr(1) = 'idle' then
  begin
    try
      Listeners[0].Accept(50);
    except
      on E: ETimeoutError do
        Write('.');
    end;
    Flush(Output);
    Sleep(60000);
  end
  else
  begin
    // The second connection goes to the child of this child
    Write('.');
    Flush(Output);
    Serve(Listeners[0], 'the relay', 1);
    ExitCode := Integer(Server(['serve', 'the grandchild', '1'], Listeners[0]).Status.Code);
  end;
end.
