// puy-test: test-net, clock=0, random=12345
program HttpClientDialerProxy;

// A custom dialer bypasses the environment proxy for both the original request and a redirect.
// The origin receives the origin-form target and no proxy credentials.
uses
  Puy.Net.Http, Puy.Net.HttpClient, Puy.Net.HttpServer, Puy.Net.Sockets, Puy.OS, Puy.Tasks;

begin
  var Proxy := THttpServer.Create(
    function(const Request: THttpServerRequest): THttpServerResponse
    begin
      WriteLn('unexpected proxy request: ', Request.Target);
      Result := THttpServerResponse.Text('proxy');
    end);
  Proxy.Listen(TIPEndPoint.Parse('127.0.0.1:0'));
  var ProxyRunning := TTask.Future(procedure begin Proxy.Run; end);
  SetEnvironmentVariable('http_proxy', 'http://user:pass@' + Proxy.LocalEndPoints[0].ToString);

  var Origin := THttpServer.Create(
    function(const Request: THttpServerRequest): THttpServerResponse
    begin
      WriteLn(Request.Method, ' ', Request.Target, ' Host=', Request.Headers.Value('Host'),
        ' proxy credentials: ', Request.Headers.Contains('Proxy-Authorization'));
      if Request.Path = '/start' then
        Exit(THttpServerResponse.Redirect('http://redirect.test/final'));
      Result := THttpServerResponse.Text('origin');
    end);
  Origin.Listen(TIPEndPoint.Parse('127.0.0.1:0'));
  var OriginRunning := TTask.Future(procedure begin Origin.Run; end);

  var Client := THTTPClient.Create;
  WriteLn('proxy configured: ', Client.ProxySettings.ProxyFor('http://origin.test/') <> '');
  Client.ConnectionTimeout := 5000;
  Client.ResponseTimeout := 5000;
  Client.Dialer := TTcpDialer.Create('127.0.0.1', Origin.LocalEndPoints[0].Port);
  Client.CustomHeaders['Proxy-Authorization'] := 'Basic Y2FsbGVyOnBhc3M=';
  WriteLn(Client.Get('http://origin.test/start').ContentAsString);
  Origin.Shutdown;
  OriginRunning.Wait;
  Proxy.Shutdown;
  ProxyRunning.Wait;
end.
