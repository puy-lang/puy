program http_proxy_for;

// TProxySettings.ProxyFor picks the proxy of a connection as THTTPClient does: HttpProxy for
// http:// and ws://, HttpsProxy for https:// and wss://, none for other schemes, and NoProxy and
// BypassLoopback with the default port of the scheme. THttpProxyDialer checks its arguments when
// it is made, before any connection.
uses System.SysUtils, Puy.Net.Http, Puy.Net.HttpClient;

begin
  var Settings := TProxySettings.None;
  Settings.HttpProxy := 'plain.test:3128';
  Settings.HttpsProxy := 'http://secure.test:3129';
  Settings.NoProxy := 'skip.test, only80.test:80, 10.0.0.0/8';
  var URLs: TArray<string> := [
    'http://a.test/', 'ws://a.test/chat', 'https://a.test/', 'wss://a.test/chat', 'WSS://a.test/',
    'ftp://a.test/', 'ws://skip.test/', 'ws://only80.test/', 'wss://only80.test/', 'ws://only80.test:8080/',
    'wss://10.1.2.3/', 'ws://localhost/', 'ws://127.0.0.1/'];
  for var URL in URLs do
    WriteLn(URL, ' -> [', Settings.ProxyFor(URL), ']');
  Settings.BypassLoopback := True;
  WriteLn('with BypassLoopback: ws://localhost/ -> [', Settings.ProxyFor('ws://localhost/'), ']');
  Settings.HttpsProxy := '  ';
  WriteLn('blank: wss://a.test/ -> [', Settings.ProxyFor('wss://a.test/'), ']');
  try
    Settings.ProxyFor('a.test/');
  except
    on E: EArgumentException do
      WriteLn(E.ClassName, ': ', E.Message);
  end;

  var Dialer := THttpProxyDialer.Create('http://user:pw@proxy.test:3128', 'target.test', 443);
  WriteLn(Dialer.Address, ' ', Dialer.Proxy, ' ', Dialer.Host, ' ', Dialer.Port);
  WriteLn(THttpProxyDialer.Create('proxy.test:3128', '::1', 8443).Address);
  var Bad: TArray<TProc> := [
    procedure begin THttpProxyDialer.Create('socks5://proxy.test:1080', 'target.test', 443); end,
    procedure begin THttpProxyDialer.Create('http://proxy.test:x', 'target.test', 443); end,
    procedure begin THttpProxyDialer.Create('proxy.test:3128', '', 443); end,
    procedure begin THttpProxyDialer.Create('proxy.test:3128', 'target.test', 0); end,
    procedure begin THttpProxyDialer.Create('proxy.test:3128', 'target.test', 65536); end,
    procedure begin THttpProxyDialer.Create('proxy.test:3128', 'target.test', 443).Dial(-2); end,
    procedure
    begin
      var Limits := THttpLimits.ClientDefault;
      Limits.MaxHeaderCount := 0;
      THttpProxyDialer.Create('proxy.test:3128', 'target.test', 443).Limits := Limits;
    end];
  for var Call in Bad do
    try
      Call();
    except
      on E: Exception do
        WriteLn(E.ClassName, ': ', E.Message);
    end;
end.
