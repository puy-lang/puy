// puy-test: clock=1795178096000000000
program HttpCookieManager;

// TCookie.Parse and TCookieManager without the network: the attributes of Set-Cookie, cookie
// dates, the Domain and Path rules, Secure, replacing and deleting, expiry on the virtual
// clock, the order of the cookies sent, the limits, and the operations of the list.

uses
  System.SysUtils, Puy.Net.HttpClient, Puy.Testing;

function Describe(const Cookie: TCookie): string;
begin
  Result := Cookie.Name + '=' + Cookie.Value;
  if Cookie.Domain <> '' then
    Result := Result + ' domain=' + Cookie.Domain;
  if Cookie.HostOnly then
    Result := Result + ' host-only';
  if Cookie.Path <> '' then
    Result := Result + ' path=' + Cookie.Path;
  if Cookie.Persistent then
    Result := Result + ' expires=' + Cookie.Expires.ToString;
  if Cookie.Secure then
    Result := Result + ' secure';
  if Cookie.HttpOnly then
    Result := Result + ' httponly';
  if Cookie.SameSite <> '' then
    Result := Result + ' samesite=' + Cookie.SameSite;
end;

procedure ShowParse(const Text: string);
begin
  var Cookie: TCookie;
  if TCookie.TryParse(Text, Cookie) then
    WriteLn('[', Text, '] ', Describe(Cookie))
  else
    WriteLn('[', Text, '] ignored');
end;

// The Cookie header a request to URL sends.
function Header(const Manager: TCookieManager; const URL: string): string;
begin
  Result := '';
  for var Cookie in Manager.Cookies(URL) do
  begin
    if Result <> '' then
      Result := Result + '; ';
    Result := Result + Cookie.Name + '=' + Cookie.Value;
  end;
end;

procedure ShowHeader(const Manager: TCookieManager; const URL: string);
begin
  WriteLn(URL, ' -> ', Header(Manager, URL));
end;

procedure SetFrom(const Manager: TCookieManager; const URL, SetCookie: string);
begin
  Manager.SetCookies(URL, [TCookie.Parse(SetCookie)]);
end;

procedure ShowAll(const Manager: TCookieManager);
begin
  for var Cookie in Manager.AllCookies do
    WriteLn('  ', Describe(Cookie));
end;

begin
  TTestClock.Freeze;
  WriteLn('-- parsing');
  ShowParse('a=b');
  ShowParse('  a = b c  ; Path=/x; Domain=.Example.TEST; Secure; HttpOnly; SameSite=Lax');
  ShowParse('a="quoted"; path=; domain=');
  ShowParse('a=b; Path=relative');
  ShowParse('a=; Max-Age=60');
  ShowParse('a=b; Max-Age=0');
  ShowParse('a=b; Max-Age=-5; Expires=Wed, 21 Oct 2037 07:28:00 GMT');
  ShowParse('a=b; Expires=Wed, 21 Oct 2037 07:28:00 GMT; Max-Age=60');
  ShowParse('a=b; Max-Age=1x');
  ShowParse('a=b; Max-Age=99999999999999999999');
  ShowParse('no-equals');
  ShowParse('=value');
  ShowParse('a' + #1 + '=b');
  ShowParse('a=b' + #127);
  var Long: TCookie;
  WriteLn(TCookie.TryParse('a=' + StringOfChar('v', 4095), Long), ' ', Length(Long.Value), ' ',
    TCookie.TryParse('a=' + StringOfChar('v', 4096), Long));

  WriteLn('-- cookie dates');
  var Dates: TArray<string> := ['Wed, 21 Oct 2037 07:28:00 GMT', 'Wednesday, 21-Oct-37 07:28:00 GMT',
    'Wed Oct 21 07:28:00 2037', '21 october 2037 7:28:0', '2037 Oct 21 07:28:00',
    'Thu, 01 Jan 1970 00:00:00 GMT', 'Sat, 01 Jan 1601 00:00:00 GMT', 'Thu, 29 Feb 2024 12:00:00 GMT',
    'Thu, 01 Jan 69 00:00:00 GMT', 'Fri, 01 Jan 9999 00:00:00 GMT', 'Fri, 31 Dec 1600 23:59:59 GMT',
    'Fri, 30 Feb 2024 12:00:00 GMT', 'Wed, 21 Oct 2037 24:00:00 GMT', 'Wed, 21 Oct 2037',
    'Wed, 123 Oct 2037 07:28:00 GMT', 'not a date'];
  for var Date in Dates do
    ShowParse('d=1; Expires=' + Date);

  WriteLn('-- domain and path');
  var M := TCookieManager.Create;
  SetFrom(M, 'http://www.example.test/a/b/page', 'host=1');
  SetFrom(M, 'http://www.example.test/a/b/page', 'domain=1; Domain=example.test; Path=/');
  SetFrom(M, 'http://www.example.test/a/b/page', 'dotted=1; Domain=.EXAMPLE.test; Path=/a');
  SetFrom(M, 'http://www.example.test/', 'other=1; Domain=other.test');
  SetFrom(M, 'http://www.example.test/', 'below=1; Domain=sub.www.example.test');
  SetFrom(M, 'http://www.example.test/', 'tld=1; Domain=test');
  SetFrom(M, 'http://127.0.0.1/', 'ip=1');
  SetFrom(M, 'http://127.0.0.1/', 'ipdomain=1; Domain=127.0.0.1');
  SetFrom(M, 'http://127.0.0.1/', 'ipother=1; Domain=0.0.1');
  SetFrom(M, 'http://[::1]:8080/', 'v6=1');
  ShowAll(M);
  ShowHeader(M, 'http://www.example.test/a/b/c');
  ShowHeader(M, 'http://www.example.test/a/bc');
  ShowHeader(M, 'http://www.example.test/a');
  ShowHeader(M, 'http://WWW.Example.TEST:8080/ab');
  ShowHeader(M, 'http://example.test/a/b/');
  ShowHeader(M, 'http://x.www.example.test/a/b/');
  ShowHeader(M, 'http://notexample.test/');
  ShowHeader(M, 'http://127.0.0.1:9/');
  ShowHeader(M, 'http://1.127.0.0.1/');
  ShowHeader(M, 'http://[::1]/');

  WriteLn('-- default paths');
  M := TCookieManager.Create;
  var Paths: TArray<string> := ['', '/', '/one', '/one/', '/one/two', '/one/two/?q=1'];
  for var Path in Paths do
  begin
    M.Clear;
    SetFrom(M, 'http://p.test' + Path, 'c=1');
    WriteLn('[', Path, '] ', Describe(M.AllCookies[0]));
  end;

  WriteLn('-- secure');
  M := TCookieManager.Create;
  SetFrom(M, 'http://s.test/', 'plain-secure=1; Secure');
  SetFrom(M, 'https://s.test/', 'secure=1; Secure');
  SetFrom(M, 'https://s.test/', 'both=1');
  SetFrom(M, 'http://s.test/', 'secure=2');
  SetFrom(M, 'http://s.test/sub', 'secure=3; Path=/sub');
  SetFrom(M, 'http://s.test/', 'secure=4; Path=/other');
  ShowHeader(M, 'http://s.test/sub');
  ShowHeader(M, 'https://s.test/sub');
  ShowAll(M);

  WriteLn('-- replacing, expiry and deleting');
  M := TCookieManager.Create;
  SetFrom(M, 'http://e.test/', 'first=1');
  SetFrom(M, 'http://e.test/', 'second=1; Max-Age=10');
  SetFrom(M, 'http://e.test/', 'third=1; Expires=Thu, 01 Jan 2032 00:00:00 GMT');
  SetFrom(M, 'http://e.test/', 'first=2');
  ShowHeader(M, 'http://e.test/');
  TTestClock.Advance(10000);
  ShowHeader(M, 'http://e.test/');
  SetFrom(M, 'http://e.test/', 'third=gone; Max-Age=0');
  SetFrom(M, 'http://e.test/', 'never=1; Expires=Thu, 01 Jan 1970 00:00:00 GMT');
  ShowHeader(M, 'http://e.test/');
  SetFrom(M, 'http://e.test/', 'later=1; Max-Age=86400');
  SetFrom(M, 'http://e.test/', 'session=1');
  WriteLn(M.Delete('later', 'E.test', '/'), ' ', M.Delete('later', 'e.test', '/'), ' ',
    M.Delete('session', 'e.test', '/x'));
  ShowAll(M);

  WriteLn('-- order of the Cookie header');
  M := TCookieManager.Create;
  SetFrom(M, 'http://o.test/', 'root=1; Path=/');
  SetFrom(M, 'http://o.test/', 'deep=1; Path=/a/b');
  SetFrom(M, 'http://o.test/', 'mid=1; Path=/a');
  SetFrom(M, 'http://o.test/', 'root2=1; Path=/');
  SetFrom(M, 'http://o.test/', 'root=again; Path=/');
  ShowHeader(M, 'http://o.test/a/b/c');

  WriteLn('-- cookies set by hand');
  M := TCookieManager.Create;
  var Cookie := Default(TCookie);
  Cookie.Name := 'hand';
  Cookie.Value := 'made';
  Cookie.HostOnly := False;
  var Bad := Cookie;
  Bad.Name := 'semi;colon';
  var Spaced := Cookie;
  Spaced.Value := ' x';
  var Domained := Cookie;
  Domained.Name := 'domained';
  Domained.Domain := 'h.test';
  Domained.Expires := TInstant.Now.AddSeconds(5);
  Domained.Persistent := True;
  M.SetCookies('http://www.h.test/dir/page', [Cookie, Bad, Spaced, Domained]);
  ShowAll(M);
  try
    M.SetCookies('ftp://h.test/', [Cookie]);
  except
    on E: Exception do
      WriteLn(E.ClassName, ': ', E.Message);
  end;
  try
    M.Cookies('h.test/');
  except
    on E: Exception do
      WriteLn(E.ClassName, ': ', E.Message);
  end;
  try
    TCookie.Parse('nothing');
  except
    on E: Exception do
      WriteLn(E.ClassName, ': ', E.Message);
  end;

  WriteLn('-- limits');
  M := TCookieManager.Create;
  for var I := 1 to 52 do
    SetFrom(M, 'http://l.test/', 'n' + IntToStr(I) + '=1');
  var All := M.AllCookies;
  WriteLn(Length(All), ' ', All[0].Name, ' ', All[High(All)].Name);
  for var D := 1 to 60 do
    for var I := 1 to 50 do
      SetFrom(M, 'http://d' + IntToStr(D) + '.test/', 'n' + IntToStr(I) + '=1');
  All := M.AllCookies;
  WriteLn(Length(All), ' ', All[0].Domain, ' ', All[0].Name, ' ', All[High(All)].Domain, ' ',
    All[High(All)].Name);
  M.Clear;
  WriteLn(Length(M.AllCookies));
end.
