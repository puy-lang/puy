// puy-test: test-net, clock=0, random-sequence=12345
program RpcHttpClient;

// TRpcHttpClient against TRpcHttpServer over the runner's loopback network
// (docs/spec/stdlib/Puy.IO.Rpc/Http.md 7.1, 7.2, 7.4): the checks of Create, the headers it sends
// (Content-Type and Puy-Rpc-Client are its own), Call with a response and with an error envelope,
// a Call whose deadline passes, Notify with 204 and with 200, every row of the failures at the
// HTTP level, and Close.

uses
  System.SysUtils, System.Classes, Puy.Net.Sockets, Puy.Net.Http, Puy.Net.HttpServer,
  Puy.Net.HttpClient, Puy.Net.HttpRpc, Puy.IO.Rpc, Puy.Cbor, Puy.Tasks;

type
  TPair = record
    A: Integer;
    B: Integer;
  end;

var
  Rpc: TRpcHttpServer;
  // What /raw answers with
  RawStatus: Integer;
  RawBody: TBytes;

function KindName(Kind: TRemoteErrorKind): string;
begin
  Result := '';
  case Kind of
    TRemoteErrorKind.Exception: Result := 'Exception';
    TRemoteErrorKind.MethodNotFound: Result := 'MethodNotFound';
    TRemoteErrorKind.BadRequest: Result := 'BadRequest';
    TRemoteErrorKind.Canceled: Result := 'Canceled';
    TRemoteErrorKind.Disconnected: Result := 'Disconnected';
    TRemoteErrorKind.Unauthorized: Result := 'Unauthorized';
  end;
end;

function Handle(const Request: THttpServerRequest): THttpServerResponse;
begin
  if Request.Path = '/rpc' then
    Exit(Rpc.Handle(Request));
  if Request.Path = '/headers' then
  begin
    WriteLn('  server: Content-Type [', Request.Headers.Value('Content-Type'),
      '] Puy-Rpc-Client [', Request.Headers.Value('Puy-Rpc-Client'), '] X-Token [',
      Request.Headers.Value('X-Token'), ']');
    Exit(Rpc.Handle(Request));
  end;
  if Request.Path = '/raw' then
  begin
    if RawStatus = 204 then
      Exit(THttpServerResponse.Empty(204));
    Exit(THttpServerResponse.Bytes(RawBody, 'application/cbor', RawStatus));
  end;
  Result := THttpServerResponse.Text('not found', 404);
end;

procedure Expect(const Name: string; const Run: TProc);
begin
  try
    Run();
    WriteLn(Name, ': no exception');
  except
    on E: ERemoteError do
      WriteLn(Name, ': ERemoteError [', KindName(E.Kind), '] class [', E.RemoteClassName,
        '] trace ', E.RemoteStackTrace <> '', ': ', E.Message);
    on E: Exception do
      WriteLn(Name, ': ', E.ClassName, ': ', E.Message);
  end;
end;

function Envelope(Kind: Integer; const Method: string): TBytes;
begin
  var Env := Default(TRpcEnvelope);
  Env.Kind := Kind;
  Env.Method := Method;
  Result := TCbor.Serialize<TRpcEnvelope>(Env);
end;

function Pair(A, B: Integer): TPair;
begin
  Result := Default(TPair);
  Result.A := A;
  Result.B := B;
end;

begin
  var Handlers := TRpcHandlers.Create;
  Handlers.Register<TPair, Integer>('math.add',
    function(P: TPair): Integer
    begin
      Result := P.A + P.B;
    end);
  Handlers.Register<TPair, Integer>('fail',
    function(P: TPair): Integer
    begin
      raise EInvalidOperation.Create('it went wrong');
    end);
  Handlers.Register<string, Integer>('log',
    function(S: string): Integer
    begin
      WriteLn('  server: log ', S);
      Result := 0;
    end);
  Handlers.Register<Integer, Integer>('slow',
    function(Ms: Integer): Integer
    begin
      try
        Sleep(Ms);
      except
        on E: Exception do
        begin
          WriteLn('  server: slow ended with ', E.ClassName);
          raise;
        end;
      end;
      Result := Ms;
    end);
  Rpc := TRpcHttpServer.Create(Handlers);
  var Server := THttpServer.Create(Handle);
  Server.Listen(TIPEndPoint.Parse('127.0.0.1:0'));
  var Running := TTask.Future(
    procedure
    begin
      Server.Run;
    end);
  var Base := 'http://' + Server.LocalEndPoints[0].ToString;

  WriteLn('-- Create');
  Expect('ftp',
    procedure
    begin
      TRpcHttpClient.Create('ftp://x');
    end);
  Expect('no scheme',
    procedure
    begin
      TRpcHttpClient.Create('example.com/rpc');
    end);
  Expect('no host',
    procedure
    begin
      TRpcHttpClient.Create('http:/rpc');
    end);
  Expect('nil Http',
    procedure
    begin
      TRpcHttpClient.Create(Base + '/rpc', nil);
    end);
  Expect('both',
    procedure
    begin
      TRpcHttpClient.Create('ftp://x', nil);
    end);
  var Shared := THTTPClient.Create;
  var Given := TRpcHttpClient.Create('HTTPS://example.com/rpc', Shared);
  WriteLn('Url ', Given.Url, ', ClientId [', Given.ClientId, '], OnMissed ',
    Assigned(Given.OnMissed), ', OnPollError ', Assigned(Given.OnPollError));

  WriteLn('-- Call and Notify');
  var Client := TRpcHttpClient.Create(Base + '/rpc');
  WriteLn('2 + 3 = ', Client.Call<TPair, Integer>('math.add', Pair(2, 3)));
  Client.Notify<string>('log', 'noted');
  WriteLn('notified');
  Expect('error envelope',
    procedure
    begin
      Client.Call<TPair, Integer>('fail', Pair(0, 0));
    end);
  Expect('unknown method',
    procedure
    begin
      Client.Call<TPair, Integer>('missing', Pair(0, 0));
    end);
  Expect('bad name',
    procedure
    begin
      Client.Call<TPair, Integer>('a b', Pair(0, 0));
    end);
  Expect('bad name of Notify',
    procedure
    begin
      Client.Notify<string>('', 'x');
    end);
  // A notification of an unknown name or a failing handler is still 204
  Expect('Notify of an unknown name',
    procedure
    begin
      Client.Notify<string>('missing', 'x');
    end);
  // The deadline goes to the server, and the request is given up when it passes
  Expect('deadline',
    procedure
    begin
      TTask.WithTimeout(100,
        procedure
        begin
          Client.Call<Integer, Integer>('slow', 1000);
        end);
    end);
  Sleep(200);

  WriteLn('-- Headers');
  var Headed := TRpcHttpClient.Create(Base + '/headers');
  Headed.Headers.SetValue('X-Token', 'abc');
  Headed.Headers.SetValue('Content-Type', 'text/plain');
  Headed.Headers.SetValue('Puy-Rpc-Client', 'forged');
  WriteLn('1 + 1 = ', Headed.Call<TPair, Integer>('math.add', Pair(1, 1)));
  Headed.Notify<string>('log', 'headed');
  WriteLn('the headers are kept: ', Headed.Headers.Value('Content-Type'), ' ',
    Headed.Headers.Value('Puy-Rpc-Client'));

  WriteLn('-- failures at the HTTP level');
  var RawClient := TRpcHttpClient.Create(Base + '/raw');
  var Statuses: TArray<Integer> := [401, 403, 404, 500, 503];
  for var Status in Statuses do
  begin
    RawStatus := Status;
    RawBody := nil;
    Expect('Call ' + IntToStr(Status),
      procedure
      begin
        RawClient.Call<TPair, Integer>('math.add', Pair(1, 2));
      end);
    Expect('Notify ' + IntToStr(Status),
      procedure
      begin
        RawClient.Notify<string>('log', 'x');
      end);
  end;
  RawStatus := 200;
  RawBody := TEncoding.UTF8.GetBytes('not cbor');
  Expect('Call 200 not an envelope',
    procedure
    begin
      RawClient.Call<TPair, Integer>('math.add', Pair(1, 2));
    end);
  // Notify does not read the body of 200
  Expect('Notify 200 not an envelope',
    procedure
    begin
      RawClient.Notify<string>('log', 'x');
    end);
  RawBody := Envelope(2, 'math.add');
  Expect('Call 200 a notification',
    procedure
    begin
      RawClient.Call<TPair, Integer>('math.add', Pair(1, 2));
    end);
  RawStatus := 204;
  Expect('Call 204',
    procedure
    begin
      RawClient.Call<TPair, Integer>('math.add', Pair(1, 2));
    end);
  Expect('Notify 204',
    procedure
    begin
      RawClient.Notify<string>('log', 'x');
    end);
  // A connection that fails raises the exception of THTTPClient
  var Closed := TTcpListener.Listen(TIPEndPoint.Parse('127.0.0.1:0'));
  var Gone := TRpcHttpClient.Create('http://' + Closed.LocalEndPoint.ToString + '/rpc');
  Closed.Close;
  try
    Gone.Call<TPair, Integer>('math.add', Pair(1, 2));
    WriteLn('no connection: no exception');
  except
    on E: ERemoteError do
      WriteLn('no connection: ERemoteError');
    on E: Exception do
      WriteLn('no connection: not ERemoteError');
  end;

  WriteLn('-- Close');
  Client.Close;
  Client.Close;
  Expect('Call',
    procedure
    begin
      Client.Call<TPair, Integer>('math.add', Pair(1, 2));
    end);
  Expect('Notify',
    procedure
    begin
      Client.Notify<string>('log', 'x');
    end);
  Expect('Poll',
    procedure
    begin
      Client.Poll(1000);
    end);
  // The name is checked first, as for TRpcEndpoint
  Expect('Call with a bad name',
    procedure
    begin
      Client.Call<TPair, Integer>('a b', Pair(1, 2));
    end);
  // The shared THTTPClient goes on working
  Given.Close;
  WriteLn('the shared client: ', Shared.Get(Base + '/none').StatusCode);

  Running.Cancel;
  try
    Running.Wait;
  except
    on ECanceledError do
      WriteLn('server stopped');
  end;
end.
