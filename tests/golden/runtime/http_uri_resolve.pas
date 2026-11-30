program http_uri_resolve;

// Resolve follows the normal and abnormal RFC 3986 examples and keeps delimiters out of components.
uses System.SysUtils, System.Classes, Puy.Net.Http;

procedure Show(const Base: TURI; const Ref: string);
begin
  Write('[', Ref, '] ');
  try
    WriteLn(Base.Resolve(Ref).ToString);
  except
    on E: EArgumentException do WriteLn(E.ClassName, ': ', E.Message);
  end;
end;

begin
  var Base := TURI.Create('http://a/b/c/d;p?q');
  Show(Base, 'g:h');
  Show(Base, 'g');
  Show(Base, './g');
  Show(Base, 'g/');
  Show(Base, '/g');
  Show(Base, '//g');
  Show(Base, '?y');
  Show(Base, 'g?y');
  Show(Base, '#s');
  Show(Base, 'g#s');
  Show(Base, 'g?y#s');
  Show(Base, ';x');
  Show(Base, 'g;x');
  Show(Base, 'g;x?y#s');
  Show(Base, '');
  Show(Base, '.');
  Show(Base, './');
  Show(Base, '..');
  Show(Base, '../');
  Show(Base, '../g');
  Show(Base, '../..');
  Show(Base, '../../');
  Show(Base, '../../g');
  Show(Base, '../../../g');
  Show(Base, '../../../../g');
  Show(Base, '/./g');
  Show(Base, '/../g');
  Show(Base, 'g.');
  Show(Base, '.g');
  Show(Base, 'g..');
  Show(Base, '..g');
  Show(Base, './../g');
  Show(Base, './g/.');
  Show(Base, 'g/./h');
  Show(Base, 'g/../h');
  Show(Base, 'g;x=1/./y');
  Show(Base, 'g;x=1/../y');
  Show(Base, 'g?y/./x');
  Show(Base, 'g?y/../x');
  Show(Base, 'g#s/./x');
  Show(Base, 'g#s/../x');
  Show(Base, 'http:g');
  Show(Base, '?');
  Show(Base, '?#f');
  Show(Base, '//b:81/./z');
  Show(Base, '//b');
  Show(Base, 'https://b:443/p/../q');
  Show(Base, 'http://b/%2e%2e/%2F');
  Show(TURI.Create('http://a'), 'g');
  Show(TURI.Create('file://'), 'g');
  Show(Base, '../a|b?q={x}#f|{y}');
  Show(Base, '1:relative|{x}');
  Show(Base, 'a b');
  Show(Base, '/%xz');
  Show(Base, '//[::1');
  Show(Base, '//a:65536');
end.
