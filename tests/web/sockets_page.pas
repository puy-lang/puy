program SocketsPage;

// The network inside the page (docs/spec/web.md 6.2; check-web gives the case the option
// network.loopback only): a server and its clients in the same program over HTTP, server-sent
// events and WebSocket (the upgrade), port 0, a port in use, a port without a listener, and what
// the page refuses (outside the loopback addresses without network.connect, other names without
// network.resolve, TLS, UDP, the OS handle).

uses
  Puy.Net.EventStream,
  Puy.Net.HttpClient,
  Puy.Net.HttpServer,
  Puy.Net.Sockets,
  Puy.Net.WebSocket,
  Puy.Platform,
  Puy.Tasks,
  System.SysUtils;

procedure Echo(Ws: TWebSocket);
begin
  for var Msg in Ws do
    Ws.SendText('echo: ' + Msg.Text);
end;

function Handle(const Request: THttpServerRequest): THttpServerResponse;
begin
  if Request.Path = '/hello' then
    Exit(THttpServerResponse.Text('hello from ' + Request.LocalEndPoint.ToString + ' to ' +
      Request.RemoteEndPoint.Address.ToString + ', body ' + Request.ContentAsString));
  if Request.Path = '/events' then
    Exit(THttpServerResponse.EventStream(
      procedure(Writer: TEventStreamWriter)
      begin
        for var I := 1 to 3 do
          Writer.Send('tick ' + IntToStr(I), 'tick', IntToStr(I));
      end));
  if Request.Path = '/ws' then
    Exit(TWebSocket.Accept(Request, Echo));
  Result := THttpServerResponse.Text('not found', 404);
end;

procedure Attempt(const What: string; const Action: TProc);
begin
  try
    Action;
    WriteLn(What, ': done');
  except
    on E: ESocketError do
      WriteLn(What, ': ', E.ClassName, ' ', E.ErrorKind, ': ', E.Message);
    on E: Exception do
      WriteLn(What, ': ', E.ClassName, ': ', E.Message);
  end;
end;

begin
  WriteLn('network: ', TCapabilities.Network);
  var Server := THttpServer.Create(Handle);
  Server.Listen(TIPEndPoint.Create(TIPAddress.Loopback, 0));
  var Port := Server.LocalEndPoints[0].Port;
  WriteLn('port 0 listens on ', Server.LocalEndPoints[0].ToString);
  var Running := TTask.Future(
    procedure
    begin
      Server.Run;
    end);

  var Http := THTTPClient.Create;
  var Hosts: TArray<string> := ['localhost', '127.0.0.1', '[::1]'];
  for var Host in Hosts do
  begin
    var Response := Http.Post('http://' + Host + ':' + IntToStr(Port) + '/hello', 'hi');
    WriteLn('POST ', Host, ': ', Response.StatusCode, ' ', Response.ContentAsString);
  end;
  WriteLn('GET /missing: ', Http.Get('http://localhost:' + IntToStr(Port) + '/missing').StatusCode);

  var Events := Http.OpenStream('GET', 'http://localhost:' + IntToStr(Port) + '/events');
  WriteLn('events: ', Events.StatusCode, ' ', Events.HeaderValue('Content-Type'));
  for var E in TEventStreamReader.Create(Events.ContentStream) do
    WriteLn('  ', E.Event, ' ', E.Id, ': ', E.Data);

  var Ws := TWebSocket.Connect('ws://127.0.0.1:' + IntToStr(Port) + '/ws');
  Ws.SendText('one');
  WriteLn('websocket: ', Ws.Receive.Text);
  Ws.SendText('two');
  WriteLn('websocket: ', Ws.Receive.Text);
  Ws.Close;

  // A second listener on the same port, on any address
  Attempt('listen again',
    procedure
    begin
      TTcpListener.Listen(TIPEndPoint.Create(TIPAddress.Any, Port)).Close;
    end);
  // Another port is free: a listener of the page needs no server
  var Plain := TTcpListener.Listen(8080);
  WriteLn('listener: ', Plain.LocalEndPoint.Port);
  var Client := TTcpClient.Connect('localhost', 8080);
  var Accepted := Plain.Accept;
  WriteLn('accepted from ', Accepted.RemoteEndPoint.ToString, ' to ', Client.RemoteEndPoint.ToString);
  Attempt('OSHandle',
    procedure
    begin
      Plain.OSHandle;
    end);
  Client.Close;
  Accepted.Close;
  Plain.Close;

  Attempt('connect to a port without a listener',
    procedure
    begin
      TTcpClient.Connect('127.0.0.1', 8081).Close;
    end);
  Attempt('connect outside',
    procedure
    begin
      TTcpClient.Connect('93.184.216.34', 80).Close;
    end);
  Attempt('resolve a name',
    procedure
    begin
      TDns.Resolve('example.com');
    end);
  Attempt('https',
    procedure
    begin
      Http.Get('https://localhost:' + IntToStr(Port) + '/hello');
    end);
  Attempt('udp',
    procedure
    begin
      TUdpSocket.Bind(0).Close;
    end);

  Server.Shutdown;
  Running.Wait;
  WriteLn('server stopped');
end.
