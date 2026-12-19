program HttpUnsupported;

// The settings and requests the browser cannot honour are refused with ENotSupportedException
// when a request would use them, not ignored (Browser.md 2); a redirect the browser does not
// show (HandleRedirects False) is ENetHTTPClientException, and a 3xx it shows (without
// Location) is returned. Setting them does not fail.

uses
  System.SysUtils,
  System.Classes,
  Puy.Net.Tls,
  Puy.Net.HttpClient;

var
  Base: string;

procedure Check(const Name: string; const Setup: TProc<THTTPClient>; const Method: string = 'GET';
  const Path: string = '/text'; const Source: TStream = nil);
begin
  var Client := THTTPClient.Create;
  Setup(Client);
  try
    WriteLn(Name, ': ', Client.Execute(Method, Base + Path, Source).StatusCode);
  except
    on E: Exception do
      WriteLn(Name, ': ', E.ClassName, ': ', E.Message);
  end;
end;

begin
  Base := GetEnvironmentVariable('PUY_TEST_HTTP');
  Check('default', procedure(C: THTTPClient) begin end);
  Check('proxy', procedure(C: THTTPClient)
    begin
      C.ProxySettings := TProxySettings.Create('http://proxy.example:8080');
    end);
  Check('no proxy for it', procedure(C: THTTPClient)
    begin
      var P := TProxySettings.Create('http://proxy.example:8080');
      P.NoProxy := '127.0.0.1';
      C.ProxySettings := P;
    end);
  Check('tls', procedure(C: THTTPClient)
    begin
      var T := Default(TTlsClientOptions);
      T.DangerousAcceptAnyCertificate := True;
      C.TlsOptions := T;
    end);
  Check('dialer', procedure(C: THTTPClient)
    begin
      C.Dialer := THttpProxyDialer.Create('http://proxy.example:8080', 'example.com', 80);
    end);
  Check('max redirects', procedure(C: THTTPClient)
    begin
      C.MaxRedirects := 3;
    end);
  Check('insecure redirects', procedure(C: THTTPClient)
    begin
      C.AllowInsecureRedirects := True;
    end);
  Check('cookie', procedure(C: THTTPClient)
    begin
      C.CookieManager.SetCookies(Base + '/', [TCookie.Parse('a=1')]);
    end);
  Check('cookie of another host', procedure(C: THTTPClient)
    begin
      C.CookieManager.SetCookies('http://example.com/', [TCookie.Parse('a=1')]);
    end);
  Check('cookies off', procedure(C: THTTPClient)
    begin
      C.CookieManager.SetCookies(Base + '/', [TCookie.Parse('a=1')]);
      C.AllowCookies := False;
    end);
  Check('trace', procedure(C: THTTPClient) begin end, 'TRACE');
  Check('get with a body', procedure(C: THTTPClient) begin end, 'GET', '/echo',
    TBytesStream.Create(TEncoding.UTF8.GetBytes('x')));
  Check('redirect not followed', procedure(C: THTTPClient)
    begin
      C.HandleRedirects := False;
    end, 'GET', '/redirect');
  Check('redirect without Location', procedure(C: THTTPClient)
    begin
      C.HandleRedirects := False;
    end, 'GET', '/no-location');
  Check('not a redirect', procedure(C: THTTPClient)
    begin
      C.HandleRedirects := False;
    end);
  Check('send timeout ignored', procedure(C: THTTPClient)
    begin
      C.SendTimeout := 1;
    end);
end.
