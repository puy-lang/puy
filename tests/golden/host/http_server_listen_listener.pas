// puy-test: test-net, clock=1795178096000000000, random=12345
program HttpServerListenListener;

// THttpServer.Listen(Listener) serves a listener made elsewhere and closes it as its own when
// Run ends. It refuses nil, a closed listener, and any listener while it runs.
uses
  System.SysUtils, Puy.Net.Sockets, Puy.Net.Http, Puy.Net.HttpServer, Puy.Tasks;

function Exchange(const Client: TTcpClient; const Request: string): string;
begin
  Client.WriteText(Request);
  var Reader := THttpReader.Create(Client, THttpLimits.ClientDefault);
  var Head := Reader.ReadResponseHead;
  var Body := Reader.OpenResponseBody(Head, 'GET');
  var Bytes: TBytes;
  SetLength(Bytes, 100);
  var N := Body.Read(Bytes, 0, Length(Bytes));
  Result := IntToStr(Head.StatusCode) + ' ' + TEncoding.UTF8.GetString(Bytes, 0, N);
end;

begin
  var Server := THttpServer.Create(
    function(const Request: THttpServerRequest): THttpServerResponse
    begin
      Result := THttpServerResponse.Text('hello ' + Request.Path);
    end);
  try
    Server.Listen(TTcpListener(nil));
  except
    on E: EArgumentNilException do WriteLn(E.ClassName, ': ', E.Message);
  end;
  var Closed := TTcpListener.Listen(TIPEndPoint.Parse('127.0.0.1:0'));
  Closed.Close;
  try
    Server.Listen(Closed);
  except
    on E: EInOutError do WriteLn(E.ClassName, ': ', E.Message);
  end;
  var Listener := TTcpListener.Listen(TIPEndPoint.Parse('127.0.0.1:0'));
  Server.Listen(Listener);
  WriteLn('same end point: ', Server.LocalEndPoints[0] = Listener.LocalEndPoint);
  var Running := TTask.Future(
    procedure
    begin
      Server.Run;
    end);
  TTask.Yield;
  try
    Server.Listen(TTcpListener.Listen(TIPEndPoint.Parse('127.0.0.1:0')));
  except
    on E: EInOutError do WriteLn('unexpected ', E.Message);
    on E: EInvalidOperation do WriteLn(E.ClassName, ': ', E.Message);
  end;
  var Client := TTcpClient.Connect(Listener.LocalEndPoint);
  WriteLn(Exchange(Client, 'GET /there HTTP/1.1'#13#10'Host: x'#13#10#13#10));
  Server.Shutdown;
  Running.Wait;
  try
    Listener.Accept;
  except
    on E: EInOutError do WriteLn('after Run: ', E.Message);
  end;
end.
