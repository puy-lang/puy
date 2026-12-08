// puy-test: test-net, clock=1795178096000000000, random=12345
program HttpClientProxy;

// THTTPClient through an http:// proxy (a THttpServer standing in for one): the proxy URLs it
// reads from the environment (lower case first, HTTP_PROXY not under CGI), the absolute-form
// target and the Proxy-Authorization a request carries, the user name and password of a URL as
// Authorization, the hosts no_proxy and loopback send directly, one proxy connection carrying
// requests to several hosts, 407 and the proxy URLs it refuses. Loopback hosts go directly
// with the settings from the environment and through the proxy with assigned ones; the caller's
// Proxy-Authorization reaches the proxy and never a server reached directly.

uses
  System.SysUtils, System.Classes, System.Generics.Collections, Puy.OS, Puy.Net.Sockets,
  Puy.Net.Http, Puy.Net.HttpServer, Puy.Net.HttpClient, Puy.Tasks;

var
  Seen: TList<Integer>;

// What reached the proxy: the connection (#1 for the first), the target and the headers the
// proxy cares about.
function HandleProxy(const Request: THttpServerRequest): THttpServerResponse;
begin
  var Port := Request.RemoteEndPoint.Port;
  if Seen.IndexOf(Port) < 0 then
    Seen.Add(Port);
  if Request.Headers.Value('Host') = 'locked.test' then
    Exit(THttpServerResponse.Text('who are you', 407));
  var Text := 'proxy #' + IntToStr(Seen.IndexOf(Port) + 1) + ' ' + Request.Method + ' ' +
    Request.Target + ' Host=' + Request.Headers.Value('Host');
  var Names: TArray<string> := ['Authorization', 'Proxy-Authorization'];
  for var Name in Names do
    if Request.Headers.Contains(Name) then
      Text := Text + ' ' + Name + '=' + Request.Headers.Value(Name);
  Result := THttpServerResponse.Text(Text);
end;

function HandleOrigin(const Request: THttpServerRequest): THttpServerResponse;
begin
  var Text := 'origin ' + Request.Target;
  if Request.Headers.Contains('Proxy-Authorization') then
    Text := Text + ' Proxy-Authorization=' + Request.Headers.Value('Proxy-Authorization');
  Result := THttpServerResponse.Text(Text);
end;

function Start(const Handler: THttpHandler; out Running: IFuture<Boolean>): string;
begin
  var Server := THttpServer.Create(Handler);
  Server.Listen(TIPEndPoint.Parse('127.0.0.1:0'));
  Running := TTask.Future<Boolean>(
    function: Boolean
    begin
      Server.Run;
      Result := True;
    end);
  Result := Server.LocalEndPoints[0].ToString;
end;

procedure Stop(const Running: IFuture<Boolean>);
begin
  Running.Cancel;
  try
    Running.Wait;
  except
    on ECanceledError do
    begin
    end;
  end;
end;

procedure Show(const Settings: TProxySettings);
begin
  WriteLn('  http=[', Settings.HttpProxy, '] https=[', Settings.HttpsProxy, '] no=[',
    Settings.NoProxy, ']');
end;

procedure Fetch(const Client: THTTPClient; const URL: string; const Headers: THttpHeaders = nil);
begin
  try
    var Response := Client.Get(URL, Headers);
    WriteLn(URL, ' -> ', Response.StatusCode, ' ', Response.ContentAsString);
  except
    on E: Exception do
      WriteLn(URL, ' -> ', E.ClassName, ': ', E.Message);
  end;
end;

begin
  Seen := TList<Integer>.Create;
  var ProxyRunning: IFuture<Boolean>;
  var OriginRunning: IFuture<Boolean>;
  var Proxy := Start(HandleProxy, ProxyRunning);
  var Origin := Start(HandleOrigin, OriginRunning);

  WriteLn('-- the environment');
  var Client := THTTPClient.Create;
  Show(Client.ProxySettings);
  SetEnvironmentVariable('HTTP_PROXY', 'upper.test:1');
  SetEnvironmentVariable('https_proxy', 'http://secure-proxy.test:3128');
  SetEnvironmentVariable('NO_PROXY', 'skip.test');
  Show(TProxySettings.FromEnvironment);
  SetEnvironmentVariable('http_proxy', Proxy);
  Show(TProxySettings.FromEnvironment);
  // Under CGI the upper-case HTTP_PROXY may come from the request; the lower case is still read.
  SetEnvironmentVariable('REQUEST_METHOD', 'GET');
  RemoveEnvironmentVariable('http_proxy');
  Show(TProxySettings.FromEnvironment);
  SetEnvironmentVariable('http_proxy', Proxy);
  Show(TProxySettings.FromEnvironment);
  RemoveEnvironmentVariable('REQUEST_METHOD');
  RemoveEnvironmentVariable('HTTP_PROXY');
  RemoveEnvironmentVariable('https_proxy');

  WriteLn('-- requests through the proxy');
  Client := THTTPClient.Create;
  Fetch(Client, 'http://origin.test/a/b?c=d#frag');
  Fetch(Client, 'http://other.test:8080/');
  Fetch(Client, 'http://user:p%40ss@origin.test/private');
  var Headers := THttpHeaders.Create;
  Headers.Add('Authorization', 'Bearer mine');
  Fetch(Client, 'http://user:pass@origin.test/mine', Headers);
  // no_proxy and loopback go directly: skip.test cannot be resolved, the origin answers itself.
  Fetch(Client, 'http://skip.test/');
  Fetch(Client, 'http://' + Origin + '/direct');
  Headers := THttpHeaders.Create;
  Headers.Add('Proxy-Authorization', 'Basic Y2FsbGVyOmtleQ==');
  Fetch(Client, 'http://origin.test/caller-proxy-credentials', Headers);
  Fetch(Client, 'http://' + Origin + '/direct-without-proxy-credentials', Headers);
  Fetch(Client, 'http://locked.test/', Headers);
  Fetch(Client, 'http://locked.test/');
  RemoveEnvironmentVariable('http_proxy');
  RemoveEnvironmentVariable('NO_PROXY');

  WriteLn('-- ProxySettings');
  Client := THTTPClient.Create;
  Show(Client.ProxySettings);
  Show(TProxySettings.Create('http://proxy.test:3128'));
  Show(TProxySettings.Create('proxy.test', 3128, 'us er', 'p@ss:'));
  Show(TProxySettings.Create('::1', 8080));
  Client.ProxySettings := TProxySettings.Create('http://us%20er:p%40ss@' + Proxy);
  // Assigned settings send loopback hosts through the proxy too.
  Fetch(Client, 'http://' + Origin + '/loopback-through-proxy');
  Fetch(Client, 'http://origin.test/with-credentials');
  Fetch(Client, 'http://locked.test/');
  Client.ProxySettings := TProxySettings.None;
  Fetch(Client, 'http://origin.test/none');

  WriteLn('-- no_proxy');
  var Settings := TProxySettings.Create(Proxy);
  Settings.NoProxy := ' skip.test, .dot.test,*.star.test,port.test:8080,10.0.0.0/8,192.0.2.7,[2001:db8::1]:81,2001:db8::2';
  Client.ProxySettings := Settings;
  var URLs: TArray<string> := ['http://skip.test/', 'http://a.skip.test/', 'http://noskip.test/', 'http://dot.test/',
    'http://a.dot.test/', 'http://a.star.test/', 'http://port.test:8080/', 'http://port.test/',
    'http://10.1.2.3/', 'http://11.1.2.3/', 'http://192.0.2.7/', 'http://[2001:db8::1]:81/',
    'http://[2001:db8::1]/', 'http://[2001:db8::2]/', 'http://localhost:1/', 'http://a.localhost:1/',
    'http://127.1.2.3:1/', 'http://[::1]:1/'];
  for var URL in URLs do
  begin
    var Client2 := THTTPClient.Create;
    Client2.ProxySettings := Settings;
    Client2.ConnectionTimeout := 100;
    try
      var Response := Client2.Get(URL);
      WriteLn(URL, ' proxied: ', Response.ContentAsString);
    except
      on E: Exception do
        WriteLn(URL, ' direct: ', E.ClassName);
    end;
  end;
  Settings.NoProxy := '*';
  Client.ProxySettings := Settings;
  Fetch(Client, 'http://origin.test/');

  WriteLn('-- proxy URLs it refuses');
  URLs := ['socks5://proxy.test:1080', 'https://proxy.test', 'http://', 'http://proxy.test:x'];
  for var URL in URLs do
  begin
    Client.ProxySettings := TProxySettings.Create(URL);
    Fetch(Client, 'http://origin.test/');
  end;
  // The proxy for https:// is another one; a request to https:// with none goes directly.
  Settings := TProxySettings.None;
  Settings.HttpsProxy := 'socks5://proxy.test:1080';
  Client.ProxySettings := Settings;
  Fetch(Client, 'http://' + Origin + '/plain');
  Fetch(Client, 'https://secure.test/');

  Stop(ProxyRunning);
  Stop(OriginRunning);
  Seen.Free;
end.
