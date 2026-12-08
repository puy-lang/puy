// puy-test: test-net, clock=1795178096000000000, random=12345
program HttpClientCookies;

// THTTPClient keeps the cookies of its responses in its TCookieManager and sends them: the
// Set-Cookie of each response (a redirect's too), the Cookie header joined after the caller's,
// a cookie deleted with Max-Age=0, another origin after a redirect, AllowCookies off, a manager
// shared by two clients, and a nil manager.

uses
  System.SysUtils, Puy.Net.Sockets, Puy.Net.Http, Puy.Net.HttpServer, Puy.Net.HttpClient,
  Puy.Tasks;

var
  Other: string;

// /set?<Set-Cookie>&<Set-Cookie>... sets each (URL-encoded) value; /set-and-go?<Set-Cookie> sets
// it and redirects to /seen; /away redirects to the other listener; anything else tells the
// Cookie headers it received.
function Handle(const Request: THttpServerRequest): THttpServerResponse;
begin
  if Request.Path = '/set' then
  begin
    Result := THttpServerResponse.Text('set');
    for var Item in Request.Query.Split(['&']) do
      Result.Headers.Add('Set-Cookie', TURI.URLDecode(Item));
    Exit;
  end;
  if Request.Path = '/set-and-go' then
  begin
    Result := THttpServerResponse.Redirect('/seen');
    Result.Headers.Add('Set-Cookie', TURI.URLDecode(Request.Query));
    Exit;
  end;
  if Request.Path = '/away' then
    Exit(THttpServerResponse.Redirect(Other + '/seen', 307));
  var Text := Request.Path + ':';
  for var Value in Request.Headers.Values('Cookie') do
    Text := Text + ' [' + Value + ']';
  Result := THttpServerResponse.Text(Text);
end;

procedure Show(const Response: IHTTPResponse);
begin
  WriteLn(Response.StatusCode, ' ', Response.ContentAsString);
end;

function SetURL(const Base: string; const Cookies: array of string): string;
begin
  Result := Base + '/set?';
  for var I := 0 to High(Cookies) do
  begin
    if I > 0 then
      Result := Result + '&';
    Result := Result + TURI.URLEncode(Cookies[I]);
  end;
end;

procedure ShowAll(const Manager: TCookieManager);
begin
  for var Cookie in Manager.AllCookies do
    WriteLn('  ', Cookie.Name, '=', Cookie.Value, ' ', Cookie.Domain, ' ', Cookie.Path);
end;

begin
  var Server := THttpServer.Create(Handle);
  Server.Listen(TIPEndPoint.Parse('127.0.0.1:0'));
  Server.Listen(TIPEndPoint.Parse('[::1]:0'));
  var Running := TTask.Future(
    procedure
    begin
      Server.Run;
    end);
  var Base := 'http://' + Server.LocalEndPoints[0].ToString;
  Other := 'http://' + Server.LocalEndPoints[1].ToString;
  var Client := THTTPClient.Create;
  WriteLn('AllowCookies=', Client.AllowCookies);

  WriteLn('-- stored and sent');
  Show(Client.Get(SetURL(Base, ['a=1; Path=/', 'b=2; Path=/sub', 'bad'])));
  Show(Client.Get(Base + '/seen'));
  Show(Client.Get(Base + '/sub/seen'));
  ShowAll(Client.CookieManager);

  WriteLn('-- the caller''s Cookie first');
  var Headers := THttpHeaders.Create;
  Headers.Add('Cookie', 'x=9');
  Show(Client.Get(Base + '/seen', Headers));
  Client.CustomHeaders['Cookie'] := 'custom=1';
  Show(Client.Get(Base + '/seen'));
  Show(Client.Get(Base + '/seen', Headers));
  Client.CustomHeaders['Cookie'] := '';

  WriteLn('-- replaced and deleted');
  Show(Client.Get(SetURL(Base, ['a=one', 'b=gone; Path=/sub; Max-Age=0'])));
  Show(Client.Get(Base + '/sub/seen'));

  WriteLn('-- redirects');
  Show(Client.Get(Base + '/set-and-go?' + TURI.URLEncode('r=1')));
  Client.CookieManager.SetCookies(Other, [TCookie.Parse('there=1')]);
  Show(Client.Get(Base + '/away', Headers));

  WriteLn('-- AllowCookies off');
  Client.AllowCookies := False;
  Show(Client.Get(SetURL(Base, ['off=1'])));
  Show(Client.Get(Base + '/seen', Headers));
  Client.AllowCookies := True;
  Show(Client.Get(Base + '/seen'));

  WriteLn('-- a shared manager');
  var Second := THTTPClient.Create;
  Second.CookieManager := Client.CookieManager;
  Second.Get(SetURL(Base, ['second=1']));
  Show(Client.Get(Base + '/seen'));
  var Fresh := THTTPClient.Create;
  Show(Fresh.Get(Base + '/seen'));
  try
    Fresh.CookieManager := nil;
  except
    on E: Exception do
      WriteLn(E.ClassName, ': ', E.Message);
  end;

  Server.Shutdown;
  Running.Wait;
end.
