program RpcJobs;

// One table of RPC handlers (TRpcHandlers) served to WebSocket clients and to HTTP clients at
// once, over the loopback interface. A handler notifies its caller through Context.Peer the same
// way whichever the transport is: over a WebSocket the notification is sent at once, over HTTP it
// waits in the client's event queue until the client polls (TRpcHttpClient.Poll).
//
// Both entries check the bearer token with the same THttpRequestAuthorizer: the WebSocket before
// the upgrade (TWebSocketAcceptOptions.Authorize), the HTTP entry on every request
// (TRpcHttpServerOptions.Authorize). The endpoint of a WebSocket takes the identity of the
// handshake (Rpc.Identity := Ws.Identity), so a shared handler reads Context.Identity on both.
// An entry without Authorize would let anyone use up the room for clients of its event queue
// (docs/spec/stdlib/Puy.IO.Rpc/Http.md 5.2, 6.2).

uses
  Puy.IO.Rpc,
  Puy.Isolates,
  Puy.Net.Http,
  Puy.Net.HttpClient,
  Puy.Net.HttpRpc,
  Puy.Net.HttpServer,
  Puy.Net.Sockets,
  Puy.Net.WebSocket,
  Puy.Tasks,
  System.Generics.Collections,
  System.SysUtils;

type
  TJobRequest = record
    Name: string;
    Steps: Integer;
  end;

  TProgress = record
    Job: string;
    Step: Integer;
    Steps: Integer;
  end;

  TNotice = record
    // The user ID to tell; the server looks the clients up
    UserId: string;
    Text: string;
  end;

var
  // Bearer token -> user ID. In a real service the tokens come from an identity provider.
  Tokens: TDictionary<string, string>;
  // User ID -> display name
  Names: TDictionary<string, string>;
  // The endpoints of the open WebSockets. The handlers run in tasks of the same isolate, which
  // take turns, so the list needs no lock.
  Sockets: TList<TRpcEndpoint>;
  Rpc: TRpcHttpServer;
  JobCount: Integer;
  Base: string;

function CheckToken(const Request: THttpServerRequest; var Identity: string): Boolean;
begin
  Result := Tokens.TryGetValue(Request.BearerToken, Identity);
end;

// Every client of the user, over both transports: the HTTP entry knows its clients by identity
// (Peers), the WebSocket endpoints are the application's own list.
function PeersOf(const UserId: string): TArray<TRpcPeer>;
begin
  Result := Rpc.Peers(UserId);
  for var Endpoint in Sockets do
    if Endpoint.Identity = UserId then
      Result := Result + [TRpcPeer(Endpoint)];
end;

function NewHandlers: TRpcHandlers;
begin
  Result := TRpcHandlers.Create;
  Result.Register<string, string>(
    'whoami',
    function(Context: TRpcContext; Unused: string): string
    begin
      Result := Names[Context.Identity] + ' (' + Context.Identity + ')';
    end
  );
  Result.Register<TJobRequest, Integer>(
    'job.start',
    function(Context: TRpcContext; Request: TJobRequest): Integer
    begin
      Inc(JobCount);
      Result := JobCount;
      // A stand-in for a real job: each step tells the caller how far it got. Context.Peer is
      // the WebSocket endpoint or the HTTP client that called; the code is the same.
      for var Step := 1 to Request.Steps do
      begin
        var P := Default(TProgress);
        P.Job := Request.Name;
        P.Step := Step;
        P.Steps := Request.Steps;
        Context.Peer.Notify<TProgress>('job.progress', P);
      end;
    end
  );
  Result.Register<TNotice, Integer>(
    'notice.send',
    function(Context: TRpcContext; Notice: TNotice): Integer
    begin
      // Notifies the clients of another user, not the caller: the server keeps no peer of the
      // call, it looks them up by the user ID
      var Text := Names[Context.Identity] + ' says: ' + Notice.Text;
      var Peers := PeersOf(Notice.UserId);
      for var Peer in Peers do
        Peer.Notify<string>('notice', Text);
      Result := Length(Peers);
    end
  );
end;

procedure ServeSocket(Ws: TWebSocket);
begin
  var Endpoint := TRpcEndpoint.Create(Ws);
  // Authorize let the token in before the upgrade: hand its identity to the endpoint, so that
  // the shared handlers read it from Context.Identity as they do over HTTP
  Endpoint.Identity := Ws.Identity;
  Endpoint.SharedHandlers := Rpc.Handlers;
  // The same as the HTTP entry's default: the peers are not trusted
  Endpoint.SendStackTraces := False;
  Sockets.Add(Endpoint);
  try
    Endpoint.Serve;
  finally
    Sockets.Remove(Endpoint);
  end;
end;

function Handle(const Request: THttpServerRequest): THttpServerResponse;
begin
  if Request.Path = '/rpc' then
    Exit(Rpc.Handle(Request));
  if Request.Path = '/ws' then
  begin
    var Options := TWebSocketAcceptOptions.Default;
    Options.Authorize := CheckToken;
    Exit(TWebSocket.Accept(Request, Options, ServeSocket));
  end;
  Result := THttpServerResponse.Text('not found', 404);
end;

function HttpClient(const Token: string): TRpcHttpClient;
begin
  var Http := THTTPClient.Create;
  Http.ProxySettings := TProxySettings.None;
  Result := TRpcHttpClient.Create('http://' + Base + '/rpc', Http);
  if Token <> '' then
    Result.Headers.SetValue('Authorization', 'Bearer ' + Token);
end;

function SocketClient(const Token: string): TRpcEndpoint;
begin
  var Options := TWebSocketClientOptions.Default;
  Options.Proxy := TProxySettings.None;
  Options.Headers := THttpHeaders.Create;
  if Token <> '' then
    Options.Headers.SetValue('Authorization', 'Bearer ' + Token);
  Result := TRpcEndpoint.Create(TWebSocket.Connect('ws://' + Base + '/ws', Options));
end;

function Describe(const P: TProgress): string;
begin
  Result := Format('%s %d/%d', [P.Job, P.Step, P.Steps]);
end;

begin
  Tokens := TDictionary<string, string>.Create;
  Tokens.Add('token-of-alice', 'u-1001');
  Tokens.Add('token-of-bob', 'u-1002');
  Names := TDictionary<string, string>.Create;
  Names.Add('u-1001', 'alice');
  Names.Add('u-1002', 'bob');
  Sockets := TList<TRpcEndpoint>.Create;

  var Options := TRpcHttpServerOptions.Default;
  // Without it every request would come as the identity '' (Http.md 5.2)
  Options.Authorize := CheckToken;
  Rpc := TRpcHttpServer.Create(NewHandlers, Options);
  var Server := THttpServer.Create(Handle);
  Server.Listen(TIPEndPoint.Create(TIPAddress.Loopback, 0));
  Base := Server.LocalEndPoints[0].ToString;
  var Running := TTask.Future(
    procedure
    begin
      Server.Run;
    end
  );

  // Alice has a WebSocket client and an HTTP client open at the same time. Their handlers put
  // what came on a channel each, which the main program reads in turn: the output keeps its
  // order whichever transport answers first.
  var OverSocket := TChannel<string>.Create(8);
  var OverHttp := TChannel<string>.Create(8);
  var AliceWs := SocketClient('token-of-alice');
  // A notification comes to a registered handler; what it returns is dropped
  AliceWs.Register<TProgress, Integer>(
    'job.progress',
    function(P: TProgress): Integer
    begin
      OverSocket.Send('progress ' + Describe(P));
      Result := 0;
    end
  );
  AliceWs.Register<string, Integer>(
    'notice',
    function(Text: string): Integer
    begin
      OverSocket.Send('notice: ' + Text);
      Result := 0;
    end
  );
  var AliceHttp := HttpClient('token-of-alice');
  AliceHttp.OnEvent<TProgress>(
    'job.progress',
    procedure(P: TProgress)
    begin
      OverHttp.Send('progress ' + Describe(P));
    end
  );
  AliceHttp.OnEvent<string>(
    'notice',
    procedure(Text: string)
    begin
      OverHttp.Send('notice: ' + Text);
    end
  );

  TTask.Group(
    procedure(G: TTaskGroup)
    begin
      G.Future(
        procedure
        begin
          AliceWs.Serve;
        end
      );
      // Every 100 ms, up to 50 ms more so that many clients do not poll at the same moment
      G.Future(
        procedure
        begin
          AliceHttp.Poll(100, 50);
        end
      );

      WriteLn('over WebSocket, whoami: ', AliceWs.Call<string, string>('whoami', ''));
      WriteLn('over HTTP, whoami: ', AliceHttp.Call<string, string>('whoami', ''));

      var Job := Default(TJobRequest);
      Job.Name := 'resize';
      Job.Steps := 3;
      WriteLn('over WebSocket, job ', AliceWs.Call<TJobRequest, Integer>('job.start', Job));
      for var I := 1 to Job.Steps do
        WriteLn('  WebSocket client: ', OverSocket.Receive);

      Job.Name := 'export';
      Job.Steps := 2;
      // Call waits for the first poll, so the handler's Peer knows this client
      WriteLn('over HTTP, job ', AliceHttp.Call<TJobRequest, Integer>('job.start', Job));
      for var I := 1 to Job.Steps do
        WriteLn('  HTTP client: ', OverHttp.Receive);

      // Bob, over HTTP without polling, tells every client of alice
      var Bob := HttpClient('token-of-bob');
      var Notice := Default(TNotice);
      Notice.UserId := 'u-1001';
      Notice.Text := 'lunch at noon?';
      WriteLn('bob reached ', Bob.Call<TNotice, Integer>('notice.send', Notice), ' clients');
      WriteLn('  WebSocket client: ', OverSocket.Receive);
      WriteLn('  HTTP client: ', OverHttp.Receive);
      Bob.Close;

      AliceHttp.Close;
      AliceWs.Close;
    end
  );

  // Without a token neither entry lets the client in
  var Stranger := HttpClient('');
  try
    Stranger.Call<string, string>('whoami', '');
  except
    on E: ERemoteError do
      WriteLn('over HTTP without a token: ', E.Message);
  end;
  Stranger.Close;
  try
    SocketClient('').Close;
  except
    on E: EWebSocketHandshakeError do
      WriteLn('over WebSocket without a token: refused with ', E.StatusCode);
  end;

  Server.Shutdown;
  Running.Wait;
  Sockets.Free;
  Names.Free;
  Tokens.Free;
  WriteLn('server stopped');
end.
