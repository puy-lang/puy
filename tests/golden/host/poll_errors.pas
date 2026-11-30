// puy-test: test-net, clock=0
program PollErrors;

// Misuse of a TPoll: a backend the host has no wait sets of, registering twice, changing or
// removing what is not registered, a nil item, a bad timeout, a closed item, a stream that
// cannot be polled and a host stream without a poll source.
uses
  System.SysUtils, System.Classes, Puy.IO, Puy.IO.Poll, Puy.Net.Sockets, Puy.Platform;

type
  // A stream of its own that does not say how to poll it.
  TNullStream = class(TIOStream)
  protected
    function ReadCore(var Buffer: TBytes; Offset, Count: Integer): Integer; override;
    function WriteCore(const Buffer: TBytes; Offset, Count: Integer): Integer; override;
  public
    constructor Create;
  end;

constructor TNullStream.Create;
begin
  inherited Create;
end;

function TNullStream.ReadCore(var Buffer: TBytes; Offset, Count: Integer): Integer;
begin
  Result := 0;
end;

function TNullStream.WriteCore(const Buffer: TBytes; Offset, Count: Integer): Integer;
begin
  Result := Count;
end;

procedure Show(E: Exception);
begin
  WriteLn(E.ClassName, ': ', E.Message);
end;

begin
  // The runner's host has no wait sets of its own, so naming a backend is refused.
  try
    TPoll.Create(TIOBackend.Epoll);
  except
    on E: Exception do Show(E);
  end;
  try
    TPoll.Create(TIOBackend.Unavailable);
  except
    on E: Exception do Show(E);
  end;

  var Poll := TPoll.Create;
  var Listener := TTcpListener.Listen(TIPEndPoint.Create(TIPAddress.Loopback, 0));
  Poll.Add(Listener, [TPollEvent.Read]);
  try
    Poll.Add(Listener, [TPollEvent.Write]);
  except
    on E: Exception do Show(E);
  end;
  var Other := TTcpListener.Listen(TIPEndPoint.Create(TIPAddress.Loopback, 0));
  try
    Poll.Modify(Other, [TPollEvent.Read]);
  except
    on E: Exception do Show(E);
  end;
  try
    Poll.Remove(Other);
  except
    on E: Exception do Show(E);
  end;
  try
    Poll.Add(nil, [TPollEvent.Read]);
  except
    on E: Exception do Show(E);
  end;
  try
    Poll.Wait(-2);
  except
    on E: Exception do Show(E);
  end;

  // A closed item cannot be added; once closed, a registered one is gone.
  Other.Close;
  try
    Poll.Add(Other, [TPollEvent.Read]);
  except
    on E: Exception do Show(E);
  end;
  var Client := TTcpClient.Connect(Listener.LocalEndPoint);
  Client.Close;
  try
    Poll.Add(Client, [TPollEvent.Read]);
  except
    on E: Exception do Show(E);
  end;
  Listener.Close;
  try
    Poll.Remove(Listener);
  except
    on E: Exception do Show(E);
  end;

  try
    Poll.Add(TNullStream.Create, [TPollEvent.Read]);
  except
    on E: Exception do Show(E);
  end;

  // The runner gives clients of port 9 a stream the host cannot poll.
  var Discard := TTcpListener.Listen(TIPEndPoint.Create(TIPAddress.Loopback, 9));
  var Plain := TTcpClient.Connect(Discard.LocalEndPoint);
  try
    Poll.Add(Plain, [TPollEvent.Read]);
  except
    on E: Exception do Show(E);
  end;
  WriteLn('count: ', Poll.Count);
end.
