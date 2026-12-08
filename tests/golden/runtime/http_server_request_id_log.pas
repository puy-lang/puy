// puy-test: random=12345, clock=0, log-format=json
program HttpServerRequestIdLog;

// The handler, child tasks, callbacks and failure reports share the request's ID.
// The caller's log scope is restored when the server returns.

uses
  System.SysUtils, System.Classes, Puy.Net.Sockets, Puy.Net.HttpServer, Puy.Logging, Puy.Tasks;

function Handle(const Request: THttpServerRequest): THttpServerResponse;
begin
  Log.Info('handler');
  if Request.Path = '/fail' then
  begin
    var Child := TTask.Future<Integer>(
      function: Integer
      begin
        Log.Info('child task');
        Result := 0;
      end);
    Child.Value;
    raise EInvalidOperation.Create('the handler failed');
  end;
  Result := THttpServerResponse.Empty;
end;

procedure OnResponse(Request: THttpServerRequest; Info: THttpServerResponseInfo);
begin
  Log.Info('response', ['status', Info.Status]);
  if Request.Path = '/notify' then
    raise EInvalidOperation.Create('the response callback failed');
end;

procedure OnError(Request: THttpServerRequest; E: Exception);
begin
  Log.Info('error callback');
  raise EInvalidOperation.Create('the error callback failed');
end;

procedure Serve(const Server: THttpServer; const Target, Id: string);
begin
  var Input := 'GET ' + Target + ' HTTP/1.0'#13#10'X-Request-Id: ' + Id + #13#10#13#10;
  Server.ServeConnection(TBytesStream.Create(TEncoding.UTF8.GetBytes(Input)),
    Default(TIPEndPoint));
end;

begin
  var Options := THttpServerOptions.Default;
  Options.TrustRequestIdHeader := True;
  var Server := THttpServer.Create(Handle, Options);
  Server.OnResponse := OnResponse;
  Serve(Server, '/fail?query=1', 'first');
  Server.OnError := OnError;
  Serve(Server, '/fail', 'second');
  Server.OnError := nil;
  Serve(Server, '/notify', 'third');
  Log.Info('outside requests');
end.
