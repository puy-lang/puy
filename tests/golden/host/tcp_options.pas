// puy-test: test-net, clock=0
program TcpOptions;

// The socket options of TTcpClient (docs/spec/stdlib/Puy.Net.Sockets/README.md 5.5): connected
// and accepted streams start with NoDelay and a keep-alive of 15 seconds, the options read back
// as written, and the arguments are checked. The runner's network reports buffers of 64 KiB.
// A host without options raises ENotSupportedException.
uses
  System.SysUtils, System.Classes, Puy.Net.Sockets, Puy.Tasks;

procedure Show(E: Exception);
begin
  WriteLn(E.ClassName, ': ', E.Message);
end;

procedure ShowOptions(const Name: string; Client: TTcpClient);
begin
  WriteLn(Name, ': NoDelay ', Client.NoDelay, ', KeepAlive ', Client.KeepAlive, ', buffers ',
    Client.SendBufferSize, ' ', Client.ReceiveBufferSize);
end;

begin
  var Listener := TTcpListener.Listen(0);
  var Accepted := TTask.Future<TTcpClient>(
    function: TTcpClient
    begin
      Result := Listener.Accept;
    end);
  var Client := TTcpClient.Connect('localhost', Listener.LocalEndPoint.Port);
  var Server := Accepted.Value;
  ShowOptions('client', Client);
  ShowOptions('server', Server);

  Client.NoDelay := False;
  Client.KeepAlive := -1;
  Client.SendBufferSize := 1000;
  Client.ReceiveBufferSize := 2000;
  ShowOptions('changed', Client);
  Client.KeepAlive := 1;
  Write(Client.KeepAlive, ' ');
  Client.KeepAlive := 32767;
  WriteLn(Client.KeepAlive);

  // Out-of-range values change nothing.
  try
    Client.KeepAlive := 0;
  except
    on E: EArgumentOutOfRangeException do Show(E);
  end;
  try
    Client.KeepAlive := 32768;
  except
    on E: EArgumentOutOfRangeException do Show(E);
  end;
  try
    Client.KeepAlive := -2;
  except
    on E: EArgumentOutOfRangeException do Show(E);
  end;
  try
    Client.SendBufferSize := 0;
  except
    on E: EArgumentOutOfRangeException do Show(E);
  end;
  try
    Client.ReceiveBufferSize := -1;
  except
    on E: EArgumentOutOfRangeException do Show(E);
  end;
  ShowOptions('unchanged', Client);

  // A closed stream has no options.
  Client.Close;
  try
    WriteLn(Client.NoDelay);
  except
    on E: EStreamError do Show(E);
  end;
  try
    Client.KeepAlive := 10;
  except
    on E: EStreamError do Show(E);
  end;
  Server.Close;
  Listener.Close;

  // The runner's network gives clients of port 9 streams without options.
  var Discard := TTcpListener.Listen(TIPEndPoint.Parse('127.0.0.1:9'));
  var Plain := TTcpClient.Connect('127.0.0.1', 9);
  try
    WriteLn(Plain.NoDelay);
  except
    on E: ENotSupportedException do WriteLn(E.ClassName, ' ', E.ErrorKind, ': ', E.Message);
  end;
  try
    Plain.KeepAlive := 10;
  except
    on E: ENotSupportedException do WriteLn(E.ClassName, ' ', E.ErrorKind, ': ', E.Message);
  end;
  Plain.Close;
  Discard.Close;
end.
