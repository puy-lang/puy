// puy-test: test-net, clock=0
program UnixErrors;

// Check the argument order, host failures, timeouts and the errors from closed endpoints.
uses
  System.SysUtils, System.Classes, Puy.Net.Sockets, Puy.Tasks;

procedure Show(E: Exception);
begin
  if E is EInOutError then
    WriteLn(E.ClassName, ' ', EInOutError(E).ErrorKind, ': ', E.Message)
  else
    WriteLn(E.ClassName, ': ', E.Message);
end;

begin
  // This path has 100 characters but occupies 200 bytes in UTF-8.
  var LongPath := StringOfChar('é', 100);
  try
    TUnixClient.Connect('', -2);
  except
    on E: EArgumentOutOfRangeException do Show(E);
  end;
  try
    TUnixClient.Connect('', 0);
  except
    on E: EArgumentException do Show(E);
  end;
  try
    TUnixClient.Connect('a' + #0 + 'b');
  except
    on E: EArgumentException do Show(E);
  end;
  try
    TUnixClient.Connect(LongPath);
  except
    on E: EArgumentException do Show(E);
  end;
  try
    TUnixListener.Listen('', 0);
  except
    on E: EArgumentException do Show(E);
  end;
  try
    TUnixListener.Listen('a' + #0 + LongPath);
  except
    on E: EArgumentException do Show(E);
  end;
  try
    TUnixListener.Listen(LongPath, 0);
  except
    on E: EArgumentException do Show(E);
  end;
  try
    TUnixListener.Listen('listener.sock', 0);
  except
    on E: EArgumentOutOfRangeException do Show(E);
  end;

  try
    TUnixClient.Connect('missing.sock');
  except
    on E: ESocketError do Show(E);
  end;
  var Listener := TUnixListener.Listen('listener.sock', 1);
  try
    TUnixListener.Listen(Listener.Path);
  except
    on E: ESocketError do Show(E);
  end;
  try
    Listener.Accept(50);
  except
    on E: ETimeoutError do Show(E);
  end;

  var Client := TUnixClient.Connect(Listener.Path);
  try
    TUnixClient.Connect(Listener.Path);
  except
    on E: ESocketError do Show(E);
  end;
  var Peer := Listener.Accept(0);
  Peer.ReadTimeout := 50;
  var Data: TBytes;
  SetLength(Data, 1);
  try
    Peer.Read(Data, 1);
  except
    on E: ETimeoutError do Show(E);
  end;
  Client.WriteText('x');
  WriteLn('read after timeout: ', Peer.Read(Data, 1));

  Client.ShutdownWrite;
  Client.ShutdownWrite;
  try
    Client.WriteText('x');
  except
    on E: EStreamError do Show(E);
  end;
  Client.Close;
  try
    Peer.WriteText('x');
  except
    on E: ESocketError do Show(E);
  end;

  var Pending := TTask.Future(
    procedure
    begin
      try
        Listener.Accept;
      except
        on E: EInOutError do Show(E);
      end;
    end);
  TTask.Yield;
  Listener.Close;
  Pending.Wait;
  try
    Listener.Accept(-2);
  except
    on E: EArgumentOutOfRangeException do Show(E);
  end;
  try
    Listener.Accept;
  except
    on E: EInOutError do Show(E);
  end;
  try
    WriteLn(Listener.Path);
  except
    on E: EInOutError do Show(E);
  end;
end.
