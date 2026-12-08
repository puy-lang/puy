// puy-test: native-only, tls, test-ext, test-net=native, random=12345
program HttpClientHttps;

// THTTPClient over HTTPS against a THttpServer with a TLS and a plain listener: requests share a
// TLS connection, the user name and password of a URL go as Authorization, a redirect
// from HTTPS to HTTP returned unless AllowInsecureRedirects, one from HTTP to HTTPS followed,
// TlsOptions reaching the handshake (ServerName, Trust), a new TlsOptions not reusing the pooled
// connections, and ConnectionTimeout covering the handshake.

uses
  System.SysUtils, System.Classes, System.Generics.Collections, Puy.Net.Sockets, Puy.Net.Tls,
  Puy.Net.Http, Puy.Net.HttpServer, Puy.Net.HttpClient, Puy.Tasks, TestExt.Tls;

var
  Seen: TList<Integer>;
  TlsBase: string;
  PlainBase: string;

function Handle(const Request: THttpServerRequest): THttpServerResponse;
begin
  if Request.Path = '/to-plain' then
    Exit(THttpServerResponse.Redirect(PlainBase + '/landed'));
  if Request.Path = '/to-tls' then
    Exit(THttpServerResponse.Redirect(TlsBase + '/landed', 301));
  var Port := Request.RemoteEndPoint.Port;
  if Seen.IndexOf(Port) < 0 then
    Seen.Add(Port);
  var Text := '#' + IntToStr(Seen.IndexOf(Port) + 1) + ' ' + Request.Path + ' tls=' +
    BoolToStr(Request.IsTls, True);
  if Request.Headers.Contains('Authorization') then
    Text := Text + ' Authorization=' + Request.Headers.Value('Authorization');
  Result := THttpServerResponse.Text(Text);
end;

procedure Fetch(const Client: THTTPClient; const URL: string);
begin
  try
    var Response := Client.Get(URL);
    Write(Response.StatusCode, ' ', Response.ContentAsString);
    if Response.HeaderValue('Location') <> '' then
      Write(' Location=', Response.HeaderValue('Location').Replace(PlainBase, '<plain>'));
    WriteLn;
  except
    on E: ETlsError do
      WriteLn(E.ClassName, ' ', E.Reason);
    on E: Exception do
      WriteLn(E.ClassName, ': ', E.Message);
  end;
end;

begin
  Seen := TList<Integer>.Create;
  var Options := Default(TTlsServerOptions);
  Options.CertificatePem := TlsTestCertificatePem('server');
  Options.PrivateKeyPem := TlsTestPrivateKeyPem('server');
  var Server := THttpServer.Create(Handle);
  Server.ListenTls(TIPEndPoint.Parse('127.0.0.1:0'), Options);
  Server.Listen(TIPEndPoint.Parse('127.0.0.1:0'));
  TlsBase := 'https://localhost:' + IntToStr(Server.LocalEndPoints[0].Port);
  PlainBase := 'http://localhost:' + IntToStr(Server.LocalEndPoints[1].Port);
  var Running := TTask.Future(
    procedure
    begin
      Server.Run;
    end);

  WriteLn('-- requests');
  var Client := THTTPClient.Create;
  Fetch(Client, TlsBase + '/one');
  Fetch(Client, TlsBase + '/two');
  Fetch(Client, 'https://user:secret@localhost:' + IntToStr(Server.LocalEndPoints[0].Port) + '/auth');

  WriteLn('-- redirects');
  Fetch(Client, TlsBase + '/to-plain');
  Client.AllowInsecureRedirects := True;
  Fetch(Client, TlsBase + '/to-plain');
  Client.AllowInsecureRedirects := False;
  Fetch(Client, PlainBase + '/to-tls');

  WriteLn('-- TlsOptions');
  var Tls := Default(TTlsClientOptions);
  Tls.ServerName := 'example.invalid';
  Client.TlsOptions := Tls;
  Fetch(Client, TlsBase + '/name');
  Tls := Default(TTlsClientOptions);
  Tls.Trust := TTlsTrust.Create;
  Tls.Trust.ReplaceWith(TlsTestRootPem('other'));
  Client.TlsOptions := Tls;
  Fetch(Client, TlsBase + '/trust');
  Tls.Trust.ReplaceWith(TlsTestRootPem('default'));
  Client.TlsOptions := Tls;
  Fetch(Client, TlsBase + '/new-connection');
  Fetch(Client, TlsBase + '/same-connection');

  WriteLn('-- ConnectionTimeout');
  // A listener that takes the connection and never answers the TLS handshake.
  var Silent := TTcpListener.Listen(TIPEndPoint.Parse('127.0.0.1:0'));
  var Holding := TTask.Future<TTcpClient>(
    function: TTcpClient
    begin
      Result := Silent.Accept(5000);
    end);
  Client := THTTPClient.Create;
  Client.ConnectionTimeout := 300;
  Fetch(Client, 'https://localhost:' + IntToStr(Silent.LocalEndPoint.Port) + '/');
  Holding.Value.Close;
  Silent.Close;

  Running.Cancel;
  try
    Running.Wait;
  except
    on ECanceledError do
    begin
    end;
  end;
  Seen.Free;
end.
