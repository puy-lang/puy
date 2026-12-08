// puy-test: test-net, clock=1795178096000000000, random=12345
program HttpServerRun;

// Run accepts on every listener, serves each connection in its own task and keeps a
// persistent connection for the next request; canceling the task that runs it closes the
// listeners and ends Run with ECanceledError.

uses
  System.SysUtils, System.Classes, Puy.Net.Sockets, Puy.Net.Http, Puy.Net.HttpServer, Puy.Tasks;

function Exchange(const Client: TTcpClient; const Request: string): string;
begin
  Client.WriteText(Request);
  var Reader := THttpReader.Create(Client, THttpLimits.ClientDefault);
  var Head := Reader.ReadResponseHead;
  var Body := Reader.OpenResponseBody(Head, 'GET');
  var Bytes: TBytes;
  SetLength(Bytes, 100);
  var N := Body.Read(Bytes, 0, Length(Bytes));
  Result := IntToStr(Head.StatusCode) + ' [' + Head.Headers.Value('Connection') + '] ' +
    TEncoding.UTF8.GetString(Bytes, 0, N);
end;

begin
  var Count := 0;
  var Server := THttpServer.Create(
    function(const Request: THttpServerRequest): THttpServerResponse
    begin
      Inc(Count);
      Result := THttpServerResponse.Text('#' + IntToStr(Count) + ' ' + Request.Path + ' from ' +
        Request.RemoteEndPoint.Address.ToString + ' to ' + Request.LocalEndPoint.ToString);
    end);
  Server.Listen(TIPEndPoint.Parse('127.0.0.1:0'));
  Server.Listen(TIPEndPoint.Parse('[::1]:0'));
  for var EndPoint in Server.LocalEndPoints do
    WriteLn('listening on ', EndPoint.ToString);
  var Running := TTask.Future(
    procedure
    begin
      Server.Run;
    end);

  // Two requests on one connection, then one that closes it.
  var Client := TTcpClient.Connect(Server.LocalEndPoints[0]);
  WriteLn(Exchange(Client, 'GET /one HTTP/1.1'#13#10'Host: a'#13#10#13#10));
  WriteLn(Exchange(Client, 'GET /two HTTP/1.1'#13#10'Host: a'#13#10#13#10));
  WriteLn(Exchange(Client, 'GET /three HTTP/1.1'#13#10'Host: a'#13#10'Connection: close'#13#10#13#10));
  var Rest: TBytes;
  SetLength(Rest, 1);
  WriteLn('closed: ', Client.Read(Rest, 1));

  var Other := TTcpClient.Connect(Server.LocalEndPoints[1]);
  WriteLn(Exchange(Other, 'GET /six HTTP/1.1'#13#10'Host: b'#13#10#13#10));

  Running.Cancel;
  try
    Running.Wait;
  except
    on E: ECanceledError do
      WriteLn('Run: ', E.ClassName);
  end;
  WriteLn('open connection closed: ', Other.Read(Rest, 1));
  try
    TTcpClient.Connect(Server.LocalEndPoints[0]);
  except
    on E: ESocketError do
      WriteLn(E.Message);
  end;
  try
    Server.Run;
  except
    on E: EInvalidOperation do
      WriteLn(E.Message);
  end;
end.
