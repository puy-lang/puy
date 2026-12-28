program ListenersTree;

// The processes of a tree have one 127.0.0.1 and one set of names of pipes (docs/spec/web.md 6.2):
// each connects to what the others listen on, a port or a name in use is refused wherever it is
// used, and a connection ends when the process at its other end is gone.

uses
  Puy.IO.Pipes,
  Puy.Net.Sockets,
  Puy.Process,
  Puy.Tasks,
  System.Classes,
  System.SysUtils;

const
  Size = 200000;

procedure WriteAll(const Stream: TStream; const Text: string);
begin
  var Bytes := TEncoding.UTF8.GetBytes(Text);
  Stream.WriteBuffer(Bytes, 0, Length(Bytes));
end;

// Count characters, or those there are before the end.
function ReadText(const Stream: TStream; Count: Integer): string;
begin
  var Bytes: TBytes;
  SetLength(Bytes, Count);
  var Got := 0;
  while Got < Count do
  begin
    var Part := Stream.Read(Bytes, Got, Count - Got);
    if Part = 0 then
      Break;
    Inc(Got, Part);
  end;
  SetLength(Bytes, Got);
  Result := TEncoding.UTF8.GetString(Bytes);
end;

function Loopback(Port: Integer): TIPEndPoint;
begin
  Result := TIPEndPoint.Create(TIPAddress.Loopback, Port);
end;

// Listens in a child: the port that is in use, one that is free, and the names of pipes.
procedure RunChild;
begin
  try
    TTcpListener.Listen(7000);
  except
    on E: ESocketError do
      WriteLn('child: 7000 ', E.ErrorKind);
  end;
  try
    TNamedPipeListener.Listen('parent');
  except
    on E: EInOutError do
      WriteLn('child: pipe ', E.ErrorKind);
  end;

  // To the parent, more than a connection holds
  var Client := TTcpClient.Connect(Loopback(7000));
  WriteAll(Client, StringOfChar('x', Size));
  Client.ShutdownWrite;
  WriteLn('child: ', Length(ReadText(Client, 2 * Size)), ' back');

  var Listener := TTcpListener.Listen(Loopback(0));
  WriteLn('child: port ', Listener.LocalEndPoint.Port);
  var Pipes := TNamedPipeListener.Listen('child');
  var Pipe := TNamedPipe.Connect('parent');
  WriteAll(Pipe, IntToStr(Listener.LocalEndPoint.Port));
  Pipe.Close;

  var Accepted := Listener.Accept(20000);
  WriteLn('child: peer ', Accepted.RemoteEndPoint.Address.ToString);
  WriteAll(Accepted, 'over tcp');
  Accepted.Close;
  var Named := Pipes.Accept(20000);
  WriteAll(Named, 'over the pipe');
  Named.Close;

  // Killed with this one open
  Accepted := Listener.Accept(20000);
  WriteAll(Accepted, 'last');
  Sleep(60000);
end;

procedure RunParent;
begin
  // A connection made while the listener opens is refused or reaches it
  var Eager := TTask.Future<string>(
    function: string
    begin
      Result := ReadText(TTcpClient.Connect(Loopback(7000)), 5);
    end
  );
  var Listener := TTcpListener.Listen(7000);
  try
    WriteAll(Listener.Accept(1000), 'eager');
    WriteLn('parent: ', Eager.Value);
  except
    on E: ETimeoutError do
      WriteLn('parent: the eager one is lost');
  end;
  var Other := TTcpListener.Listen(Loopback(0));
  WriteLn('parent: port ', Other.LocalEndPoint.Port);
  var Pipes := TNamedPipeListener.Listen('parent');
  WriteLn('parent: ', Pipes.Address, ' at ', Pipes.Path);
  try
    TNamedPipe.Connect('child');
  except
    on E: EInOutError do
      WriteLn('parent: pipe ', E.ErrorKind);
  end;

  // A pipe within the process
  var Near := TNamedPipe.Connect('parent');
  WriteAll(Near, 'near');
  WriteLn('parent: ', ReadText(Pipes.Accept, 4));

  var Child := TCommand.CreateSelf.Arg('child').Spawn;
  var Big := Listener.Accept(20000);
  // The child waits for room meanwhile
  Sleep(50);
  var Said := ReadText(Big, 2 * Size);
  WriteAll(Big, Said);
  Big.Close;
  var Port := StrToInt(ReadText(Pipes.Accept(20000), 10));

  var Client := TTcpClient.Connect(Loopback(Port));
  WriteLn('parent: ', ReadText(Client, 100));
  WriteLn('parent: ', ReadText(TNamedPipe.Connect('child'), 100));

  Client := TTcpClient.Connect(Loopback(Port));
  WriteLn('parent: ', ReadText(Client, 4));
  // In the queue of the listener, which no accept takes
  var Waiting := TTcpClient.Connect(Loopback(Port));
  Child.Kill;
  WriteLn('parent: child ', Child.Wait.ToString);
  WriteLn('parent: rest "', ReadText(Client, 100), '" "', ReadText(Waiting, 100), '"');
  try
    WriteAll(Client, 'x');
  except
    on E: ESocketError do
      WriteLn('parent: write ', E.ErrorKind);
  end;
  try
    TTcpClient.Connect(Loopback(Port));
  except
    on E: ESocketError do
      WriteLn('parent: connect ', E.ErrorKind);
  end;
  // The port and the name are free with the end of the child
  WriteLn('parent: again ', TTcpListener.Listen(Loopback(Port)).LocalEndPoint.Port = Port);
  WriteLn('parent: again ', TNamedPipeListener.Listen('child').Address);
end;

begin
  if ParamCount > 0 then
    RunChild
  else
    RunParent;
end.
