program WebSocketServer;

// The native WebSocket server the `web/` cases of the browser's WebSocket client talk to
// (`check-web` runs it on a thread of its own; docs/design/testing.md 3.12). It listens on the
// loopback interface, writes its port to the file named by its first argument and serves until
// the process ends:
//
//   /echo    sends every message back as it came (subprotocol puy.echo if offered)
//   /close   closes with 4001 'bye from server' at the first message
//   /big     sends a binary message of 3000 bytes, then reads until the end
//   /ticket  sends a ticket for /secure with the identity u-browser, then closes
//   /secure  lets in only a ticket of /ticket (TAuthTickets), says hello to its identity, then
//            echoes
//   /silent  reads nothing for 3 s (so answers no close frame), then ends
//   /rpc     a TRpcEndpoint: server.square answers; job.start calls the client's client.ask and
//            notifies client.progress before it answers

uses
  Puy.Crypto,
  Puy.IO.Rpc,
  Puy.Net.AuthTickets,
  Puy.Net.HttpServer,
  Puy.Net.Sockets,
  Puy.Net.WebSocket,
  System.IOUtils,
  System.SysUtils;

var
  Tickets: TAuthTickets;

function AcceptOptions: TWebSocketAcceptOptions;
begin
  Result := TWebSocketAcceptOptions.Default;
  // A client in Node may send an Origin other than the server's
  Result.AllowedOrigins := ['*'];
end;

procedure Echo(Ws: TWebSocket);
begin
  for var Msg in Ws do
    if Msg.IsText then
      Ws.SendText(Msg.Text)
    else
      Ws.SendBinary(Msg.Data);
end;

procedure CloseAtFirst(Ws: TWebSocket);
begin
  Ws.Receive;
  Ws.Close(4001, 'bye from server');
end;

procedure SendBig(Ws: TWebSocket);
begin
  var Data: TBytes;
  SetLength(Data, 3000);
  Ws.SendBinary(Data);
  try
    for var Msg in Ws do
    begin
    end;
  except
    // The client gives up the connection over its limit
    on E: EWebSocketError do
    begin
    end;
  end;
end;

procedure GiveTicket(Ws: TWebSocket);
begin
  Ws.SendText(Tickets.Issue('u-browser', '/secure'));
  Ws.Close;
end;

procedure Greet(Ws: TWebSocket);
begin
  Ws.SendText('hello ' + Ws.Identity);
  Echo(Ws);
end;

procedure ServeRpc(Ws: TWebSocket);
begin
  var Endpoint := TRpcEndpoint.Create(Ws);
  Endpoint.Register<Integer, Integer>(
    'server.square',
    function(N: Integer): Integer
    begin
      Result := N * N;
    end
  );
  Endpoint.Register<string, string>(
    'job.start',
    function(Name: string): string
    begin
      Endpoint.Notify<string>('client.progress', Name + ' started');
      var Answer := Endpoint.Call<string, string>('client.ask', 'go on with ' + Name + '?');
      Endpoint.Notify<string>('client.progress', Name + ' done');
      Result := Name + ': the client said ' + Answer;
    end
  );
  Endpoint.Serve;
end;

procedure StaySilent(Ws: TWebSocket);
begin
  Sleep(3000);
end;

function Handle(const Request: THttpServerRequest): THttpServerResponse;
begin
  var Options := AcceptOptions;
  if Request.Path = '/echo' then
  begin
    Options.Subprotocols := ['puy.echo'];
    Exit(TWebSocket.Accept(Request, Options, Echo));
  end;
  if Request.Path = '/close' then
    Exit(TWebSocket.Accept(Request, Options, CloseAtFirst));
  if Request.Path = '/big' then
    Exit(TWebSocket.Accept(Request, Options, SendBig));
  if Request.Path = '/ticket' then
    Exit(TWebSocket.Accept(Request, Options, GiveTicket));
  if Request.Path = '/secure' then
  begin
    Options.Authorize := Tickets.Authorizer('/secure');
    Exit(TWebSocket.Accept(Request, Options, Greet));
  end;
  if Request.Path = '/silent' then
    Exit(TWebSocket.Accept(Request, Options, StaySilent));
  if Request.Path = '/rpc' then
    Exit(TWebSocket.Accept(Request, Options, ServeRpc));
  Result := THttpServerResponse.Text('not found', 404);
end;

begin
  Tickets := TAuthTickets.Create(TCryptoRandom.Bytes(32));
  var Server := THttpServer.Create(Handle);
  Server.Listen(TIPEndPoint.Create(TIPAddress.Loopback, 0));
  // Written to a new name and moved, so that the reader never sees a part of it
  TFile.WriteAllText(ParamStr(1) + '.part', IntToStr(Server.LocalEndPoints[0].Port));
  TFile.Move(ParamStr(1) + '.part', ParamStr(1));
  Server.Run;
end.
