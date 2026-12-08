// puy-test: native-only, tls, test-ext, test-net=native, random=12345
program HttpClientHttpsProxy;

// THTTPClient sends https:// requests through an http:// proxy with CONNECT: the CONNECT request
// (target, Host, Proxy-Authorization), TLS through the tunnel with the target's name, the Host of
// the default port, one tunnel carrying several requests, the caller's Proxy-Authorization sent
// on CONNECT and not through the tunnel, and the answers of a proxy that refuses
// (403, 407) or closes without one. The proxy is written here over TTcpListener.

uses
  System.SysUtils, System.Classes, System.StrUtils, System.Generics.Collections, Puy.Net.Sockets, Puy.Net.Tls,
  Puy.Net.Http, Puy.Net.HttpServer, Puy.Net.HttpClient, Puy.Tasks, TestExt.Tls;

var
  Seen: TList<Integer>;
  Log: TList<string>;
  TlsPort: Integer;

function Handle(const Request: THttpServerRequest): THttpServerResponse;
begin
  var Port := Request.RemoteEndPoint.Port;
  if Seen.IndexOf(Port) < 0 then
    Seen.Add(Port);
  Result := THttpServerResponse.Text('#' + IntToStr(Seen.IndexOf(Port) + 1) + ' ' + Request.Path +
    ' tls=' + BoolToStr(Request.IsTls, True) + ' Host=' + Request.Headers.Value('Host') +
    ' Proxy-Authorization=[' + Request.Headers.Value('Proxy-Authorization') + ']');
end;

// Copies From to Into until From ends, then closes Into.
procedure Pump(const From, Into: TTcpClient);
begin
  var Buffer: TBytes;
  SetLength(Buffer, 16384);
  try
    var N := From.Read(Buffer, 0, Length(Buffer));
    while N > 0 do
    begin
      Into.WriteBuffer(Buffer, N);
      N := From.Read(Buffer, 0, Length(Buffer));
    end;
  except
    on EInOutError do
    begin
    end;
  end;
  Into.Close;
end;

// One connection to the proxy: answers its CONNECT by the target's host, and for good.test joins
// it to the TLS listener.
procedure ServeProxy(const Connection: TTcpClient);
begin
  var Head := THttpReader.Create(Connection, THttpLimits.ServerDefault).ReadRequestHead;
  var Line := Head.Method + ' ' + Head.Target + ' Host=' + Head.Headers.Value('Host');
  if Head.Headers.Contains('Proxy-Authorization') then
    Line := Line + ' Proxy-Authorization=' + Head.Headers.Value('Proxy-Authorization');
  Log.Add(Line);
  if StartsStr('refuse.test:', Head.Target) then
    Connection.WriteText('HTTP/1.1 403 Forbidden'#13#10'Content-Length: 0'#13#10#13#10)
  else if StartsStr('locked.test:', Head.Target) then
    Connection.WriteText('HTTP/1.1 407 Proxy Authentication Required'#13#10'Content-Length: 0'#13#10#13#10)
  else if StartsStr('good.test:', Head.Target) then
  begin
    var Upstream := TTcpClient.Connect('127.0.0.1', TlsPort);
    Connection.WriteText('HTTP/1.1 200 Connection established'#13#10#13#10);
    var Back := TTask.Future(
      procedure
      begin
        Pump(Upstream, Connection);
      end);
    Pump(Connection, Upstream);
    Back.Wait;
    Exit;
  end;
  Connection.Close;
end;

begin
  Seen := TList<Integer>.Create;
  Log := TList<string>.Create;
  var Options := Default(TTlsServerOptions);
  Options.CertificatePem := TlsTestCertificatePem('server');
  Options.PrivateKeyPem := TlsTestPrivateKeyPem('server');
  var Server := THttpServer.Create(Handle);
  Server.ListenTls(TIPEndPoint.Parse('127.0.0.1:0'), Options);
  TlsPort := Server.LocalEndPoints[0].Port;
  var Running := TTask.Future(
    procedure
    begin
      Server.Run;
    end);
  var Listener := TTcpListener.Listen(TIPEndPoint.Parse('127.0.0.1:0'));
  var Proxying := TTask.Future(
    procedure
    begin
      TTask.Group(
        procedure(Group: TTaskGroup)
        begin
          while True do
          begin
            var Connection := Listener.Accept;
            Group.Future(
              procedure
              begin
                ServeProxy(Connection);
              end);
          end;
        end);
    end);

  var Client := THTTPClient.Create;
  var Settings := TProxySettings.None;
  Settings.HttpsProxy := 'http://' + Listener.LocalEndPoint.ToString;
  Client.ProxySettings := Settings;
  // The certificate of the test server names localhost.
  var Tls := Default(TTlsClientOptions);
  Tls.ServerName := 'localhost';
  Client.TlsOptions := Tls;
  var Paths: TArray<string> := ['/one', '/two'];
  for var Path in Paths do
    WriteLn(Client.Get('https://good.test' + Path).ContentAsString);
  WriteLn(Client.Get('https://good.test:8443/port').ContentAsString);
  Settings.HttpsProxy := 'http://user:p%40ss@' + Listener.LocalEndPoint.ToString;
  Client.ProxySettings := Settings;
  WriteLn(Client.Get('https://good.test/credentials').ContentAsString);
  var Headers := THttpHeaders.Create;
  Headers.Add('Proxy-Authorization', 'Basic Y2FsbGVyOmtleQ==');
  WriteLn(Client.Get('https://good.test:9443/caller', Headers).ContentAsString);
  var URLs: TArray<string> := ['https://refuse.test/', 'https://locked.test/', 'https://silent.test/'];
  for var URL in URLs do
    try
      Client.Get(URL);
    except
      on E: Exception do
        WriteLn(URL, ': ', E.ClassName, ': ', E.Message.Replace(Listener.LocalEndPoint.ToString, '<proxy>'));
    end;
  Settings.HttpsProxy := 'http://' + Listener.LocalEndPoint.ToString;
  Client.ProxySettings := Settings;
  try
    Client.Get('https://locked.test/');
  except
    on E: Exception do
      WriteLn('without credentials: ', E.ClassName, ': ', E.Message.Replace(Listener.LocalEndPoint.ToString, '<proxy>'));
  end;
  Client := nil;

  WriteLn('-- what the proxy saw');
  for var Line in Log do
    WriteLn(Line);

  Listener.Close;
  Proxying.Cancel;
  Running.Cancel;
  var Tasks: TArray<ITask> := [Proxying, Running];
  for var Task in Tasks do
    try
      Task.Wait;
    except
      on Exception do
      begin
      end;
    end;
  Seen.Free;
  Log.Free;
end.
