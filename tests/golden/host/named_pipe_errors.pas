// puy-test: test-pipes, clock=0
program NamedPipeErrors;

// Check the argument order, the names and paths of the Unix namespace, host failures,
// timeouts and the errors of a closed listener.
uses
  System.SysUtils, System.Classes, Puy.IO.Pipes, Puy.Tasks;

procedure Show(E: Exception);
begin
  if E is EInOutError then
    WriteLn(E.ClassName, ' ', EInOutError(E).ErrorKind, ': ', E.Message)
  else
    WriteLn(E.ClassName, ': ', E.Message);
end;

procedure TryConnect(const Name: string; Timeout: Integer);
begin
  try
    TNamedPipe.Connect(Name, Timeout);
  except
    on E: Exception do Show(E);
  end;
end;

procedure TryListen(const Name: string);
begin
  try
    WriteLn(TNamedPipeListener.Listen(Name).Path);
  except
    on E: Exception do Show(E);
  end;
end;

begin
  TryConnect('', -2);
  TryConnect('', 0);
  TryConnect('a' + #0 + 'b', 0);
  TryConnect('a b', 0);
  TryConnect('\\.\pipe\svc', 0);
  TryConnect(StringOfChar('n', 100), 0);
  TryConnect('missing', 0);
  TryListen('');
  TryListen('bad:name');
  TryListen('Under_score-1.2');
  // A name with '/' is the path of the socket.
  TryListen('/tmp/app.sock');

  var Listener := TNamedPipeListener.Listen('busy');
  TryListen('busy');
  try
    Listener.Accept(-2);
  except
    on E: Exception do Show(E);
  end;
  try
    Listener.Accept(10);
  except
    on E: Exception do Show(E);
  end;

  var Waiting := TTask.Future<string>(
    function: string
    begin
      try
        Listener.Accept;
        Result := 'accepted';
      except
        on E: EInOutError do
          Result := E.ClassName + ' ' + E.Message;
      end;
    end);
  Sleep(10);
  Listener.Close;
  Listener.Close;
  WriteLn(Waiting.Value);
  try
    Listener.Accept;
  except
    on E: Exception do Show(E);
  end;
  try
    WriteLn(Listener.Path);
  except
    on E: Exception do Show(E);
  end;
end.
