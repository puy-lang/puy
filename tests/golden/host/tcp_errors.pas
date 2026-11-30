// puy-test: test-net, clock=0
program TcpErrors;

// Failures of the host raise ESocketError with the kind; misuse of a stream or a listener
// raises EStreamError, EInOutError or argument errors.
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
  var Listener := TTcpListener.Listen(TIPEndPoint.Parse('127.0.0.1:0'));
  var Port := Listener.LocalEndPoint.Port;

  // Failures of connect and listen.
  try
    TTcpClient.Connect(TIPEndPoint.Parse('127.0.0.1:1'));
  except
    on E: ESocketError do Show(E);
  end;
  try
    TTcpClient.Connect(TIPEndPoint.Create(TIPAddress.IPv6Loopback, Port));
  except
    on E: EInOutError do Show(E);
  end;
  try
    TTcpClient.Connect(TIPEndPoint.Parse('192.0.2.1:80'));
  except
    on E: ESocketError do Show(E);
  end;
  try
    TTcpClient.Connect(TIPEndPoint.Parse('127.0.0.2:' + IntToStr(Port)));
  except
    on E: ESocketError do Show(E);
  end;
  // A peer that never answers: the deadline abandons the attempt.
  try
    TTcpClient.Connect(TIPEndPoint.Parse('198.51.100.1:80'), 50);
  except
    on E: ETimeoutError do Show(E);
  end;
  try
    TTcpListener.Listen(TIPEndPoint.Create(TIPAddress.Loopback, Port));
  except
    on E: ESocketError do Show(E);
  end;
  try
    TTcpListener.Listen(TIPEndPoint.Parse('192.0.2.1:80'));
  except
    on E: ESocketError do Show(E);
  end;
  try
    TTcpListener.Listen(TIPEndPoint.Parse('127.0.0.2:80'));
  except
    on E: ESocketError do Show(E);
  end;

  // Arguments.
  try
    TTcpClient.Connect(TIPEndPoint.Create(TIPAddress.Loopback, Port), -2);
  except
    on E: EArgumentOutOfRangeException do Show(E);
  end;
  try
    TTcpListener.Listen(0, 0);
  except
    on E: EArgumentOutOfRangeException do Show(E);
  end;
  try
    Listener.Accept(-2);
  except
    on E: EArgumentOutOfRangeException do Show(E);
  end;

  // A full backlog refuses; an accept that waits too long times out and can be retried.
  var Small := TTcpListener.Listen(TIPEndPoint.Parse('127.0.0.1:9000'), 1);
  var Queued := TTcpClient.Connect(TIPEndPoint.Parse('127.0.0.1:9000'));
  try
    TTcpClient.Connect(TIPEndPoint.Parse('127.0.0.1:9000'));
  except
    on E: ESocketError do Show(E);
  end;
  var First := Small.Accept(0);
  try
    Small.Accept(50);
  except
    on E: ETimeoutError do Show(E);
  end;

  // Reads that time out leave the stream usable; the peer's close ends the stream and
  // makes writes fail.
  First.ReadTimeout := 50;
  var Data: TBytes;
  SetLength(Data, 4);
  try
    First.Read(Data, 4);
  except
    on E: ETimeoutError do Show(E);
  end;
  Queued.WriteText('late');
  WriteLn('read ', First.Read(Data, 4));
  Queued.Close;
  WriteLn('read ', First.Read(Data, 4));
  try
    First.WriteText('x');
  except
    on E: ESocketError do Show(E);
  end;

  // Misuse of a stream.
  try
    Queued.Read(Data, 1);
  except
    on E: EStreamError do Show(E);
  end;
  try
    WriteLn(Queued.RemoteEndPoint.ToString);
  except
    on E: EStreamError do Show(E);
  end;
  try
    Queued.ShutdownWrite;
  except
    on E: EStreamError do Show(E);
  end;
  First.ShutdownWrite;
  First.ShutdownWrite;
  try
    First.WriteText('x');
  except
    on E: EStreamError do Show(E);
  end;

  // Closing a listener ends a pending accept; later calls fail the same way.
  var Pending := TTask.Future(
    procedure
    begin
      try
        Small.Accept;
      except
        on E: EInOutError do Show(E);
      end;
    end);
  TTask.Yield;
  Small.Close;
  Pending.Wait;
  try
    Small.Accept;
  except
    on E: EInOutError do Show(E);
  end;
  try
    WriteLn(Small.LocalEndPoint.ToString);
  except
    on E: EInOutError do Show(E);
  end;

  // Closing a stream ends a read pending in another task.
  var Client := TTcpClient.Connect(TIPEndPoint.Create(TIPAddress.Loopback, Port));
  var Reading := TTask.Future(
    procedure
    begin
      try
        Client.Read(Data, 1);
      except
        on E: EStreamError do Show(E);
      end;
    end);
  TTask.Yield;
  Client.Close;
  Reading.Wait;

  Listener.Close;
end.
