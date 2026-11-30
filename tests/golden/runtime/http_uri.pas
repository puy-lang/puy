program http_uri;

// Absolute URIs preserve their encoded components and omit default or empty parts on composition.
uses System.SysUtils, System.Classes, Puy.Net.Http;

procedure Show(const S: string);
begin
  try
    var U := TURI.Create(S);
    WriteLn(U.Scheme, ' [', U.UserName, '] [', U.Password, '] [', U.Host, '] ', U.Port,
      ' [', U.Path, '] [', U.Query, '] [', U.Fragment, '] -> ', U.ToString);
  except
    on E: EArgumentException do WriteLn(E.ClassName, ': ', E.Message);
  end;
end;

begin
  Show('HTTP://User:pa%3Ass@EXAMPLE.Test:80/a%2Fb?q=one%20two#frag');
  Show('https://EXAMPLE.Test:');
  Show('https://name@[2001:DB8::1]:8443/?#');
  Show('https://a:443');
  Show('http://a:0');
  Show('http://:secret@a');
  Show('http://a:65535');
  Show('custom:opaque');
  Show('http://a/path#frag?still-frag');
  Show('http://a/a|b?q={x}#f|{y}');
  Show('http://u|{x}:p@A|B/');
  Show('example.com/a');
  Show('http://a/b c');
  Show('http://a/%zz');
  Show('http://a/%');
  Show('http://[::1/');
  Show('http://[not-ip]/');
  Show('http://a:99999/');
  Show('http://a:+1/');
  Show('http://猫/');
  WriteLn(TURI.ComposeURI('https', 'user', '', '::1', 443, '/a', 'q=1', 'f'));
  WriteLn(TURI.ComposeURI('http', 'u', 'p', 'localhost', 81, '/', '', ''));
  WriteLn(TURI.ComposeURI('urn', '', '', '', -1, 'a:b', '', ''));
end.
