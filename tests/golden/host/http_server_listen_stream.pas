// puy-test: test-net, test-pipes, clock=1795178096000000000, random=12345
program HttpServerListenStream;

// THttpServer.Listen takes any IStreamListener: a Unix domain socket and a named pipe serve next
// to a TCP listener, have the default end points, count toward MaxConnections, and close with
// the server.
uses
  System.SysUtils, System.Classes, Puy.IO, Puy.IO.Pipes, Puy.Net.Sockets, Puy.Net.Http,
  Puy.Net.HttpServer, Puy.Tasks;

function Get(const Client: TIOStream; const Path: string): string;
begin
  var Bytes := TEncoding.UTF8.GetBytes('GET ' + Path + ' HTTP/1.1'#13#10'Host: x'#13#10#13#10);
  Client.WriteBuffer(Bytes, Length(Bytes));
  var Reader := THttpReader.Create(Client, THttpLimits.ClientDefault);
  var Head := Reader.ReadResponseHead;
  var Body := Reader.OpenResponseBody(Head, 'GET');
  SetLength(Bytes, 200);
  var N := Body.Read(Bytes, 0, Length(Bytes));
  Result := IntToStr(Head.StatusCode) + ' ' + TEncoding.UTF8.GetString(Bytes, 0, N);
end;

// The bytes left until the server closes the connection.
function Rest(const Client: TIOStream): Integer;
begin
  var Bytes: TBytes;
  SetLength(Bytes, 100);
  Result := Client.Read(Bytes, 0, Length(Bytes));
end;

begin
  var Options := THttpServerOptions.Default;
  // Three listeners wait with a slot each, which leaves one for another connection
  Options.MaxConnections := 4;
  var Server := THttpServer.Create(
    function(const Request: THttpServerRequest): THttpServerResponse
    begin
      Result := THttpServerResponse.Text(
        Request.Path + ' remote=' + Request.RemoteEndPoint.Address.ToString + ' local=' +
        Request.LocalEndPoint.Address.ToString + ' tls=' + BoolToStr(Request.IsTls, True)
      );
    end, Options);

  // Nothing is added for nil and for a closed listener.
  try
    Server.Listen(nil);
  except
    on E: EArgumentNilException do WriteLn(E.ClassName, ': ', E.Message);
  end;
  var Closed := TUnixListener.Listen('/run/closed.sock');
  Closed.Close;
  try
    Server.Listen(Closed);
  except
    on E: EInOutError do WriteLn(E.ClassName, ': ', E.Message);
  end;
  WriteLn('listeners: ', Length(Server.LocalEndPoints));

  var Unix := TUnixListener.Listen('/run/web.sock');
  var Pipe: IStreamListener := TNamedPipeListener.Listen('web');
  Server.Listen(Unix);
  Server.Listen(Pipe);
  Server.Listen(TIPEndPoint.Parse('127.0.0.1:0'));
  WriteLn('end points: ', Server.LocalEndPoints[0].ToString, ' ',
    Server.LocalEndPoints[1].ToString, ' ', Server.LocalEndPoints[2].Address.ToString);
  var Running := TTask.Future(
    procedure
    begin
      Server.Run;
    end);

  // A persistent connection over each of them.
  var OverUnix := TUnixClient.Connect('/run/web.sock');
  WriteLn(Get(OverUnix, '/unix'));
  WriteLn(Get(OverUnix, '/unix/again'));

  // The Unix listener has taken the last slot: the pipe takes one connection with the slot it
  // held, and its next one waits until a connection ends.
  var OverPipe := TNamedPipe.Connect('web');
  WriteLn(Get(OverPipe, '/pipe'));
  var Second := TNamedPipe.Connect('web');
  var Answered := False;
  var Waiting := TTask.Future<string>(
    function: string
    begin
      Result := Get(Second, '/pipe/second');
      Answered := True;
    end);
  Sleep(50);
  WriteLn('second answered: ', Answered);
  OverUnix.Close;
  OverPipe.Close;
  WriteLn(Waiting.Value);

  var OverTcp := TTcpClient.Connect(Server.LocalEndPoints[2]);
  WriteLn(Get(OverTcp, '/tcp'));

  // A shutdown closes the idle connections and the listeners.
  Server.Shutdown;
  Running.Wait;
  WriteLn('left: ', Rest(Second), ' ', Rest(OverTcp));
  try
    Unix.Accept;
  except
    on E: EInOutError do WriteLn('unix after Run: ', E.Message);
  end;
  try
    Pipe.AcceptStream;
  except
    on E: EInOutError do WriteLn('pipe after Run: ', E.Message);
  end;
end.
