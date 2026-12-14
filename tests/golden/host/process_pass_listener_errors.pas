// puy-test: test-net
program ProcessPassListenerErrors;

// TCommand.PassListener refuses nil at once; a listener of the runner's loopback network has
// no OS handle to pass, and a closed one has nothing to pass, so Spawn fails before starting a
// child, whatever the host's Process. A program the parent passed nothing to takes no listener
// (docs/spec/stdlib/Puy.Net.Sockets/README.md 5.7).
uses
  System.SysUtils, Puy.Net.Sockets, Puy.Process;

begin
  WriteLn('passed: ', Length(TTcpListener.PassedListeners));
  try
    TCommand.Create('unused').PassListener(nil);
  except
    on E: EArgumentException do WriteLn(E.ClassName, ': ', E.Message);
  end;
  var Listener := TTcpListener.Listen(TIPEndPoint.Parse('127.0.0.1:0'));
  var Command := TCommand.Create('unused').PassListener(Listener);
  try
    Command.Spawn;
  except
    on E: ENotSupportedException do WriteLn(E.ClassName, ' ', E.ErrorKind, ': ', E.Message);
  end;
  Listener.Close;
  try
    Command.Spawn;
  except
    on E: EInOutError do WriteLn(E.ClassName, ': ', E.Message);
  end;
end.
