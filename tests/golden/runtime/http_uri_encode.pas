program http_uri_encode;

// URL encoding works on UTF-8 bytes and makes the optional form-space behavior explicit.
uses System.SysUtils, System.Classes, Puy.Net.Http;

begin
  WriteLn(TURI.URLEncode('A-z_9.~ /?+% café 猫 😀'));
  WriteLn(TURI.URLEncode('a b+c', True));
  WriteLn(TURI.URLDecode('a+b%2Bc%20d'));
  WriteLn(TURI.URLDecode('a+b%2bc%20d', True));
  WriteLn(TURI.URLDecode('%63af%C3%a9%20%E7%8C%AB%20%f0%9f%98%80'));
  WriteLn(TURI.URLDecode('café%2f猫'));
  WriteLn(TURI.URLDecode('%ff%C3%28'));
  WriteLn('[', TURI.URLEncode(''), '] [', TURI.URLDecode(''), ']');
  var ValueList: TArray<string> := ['%zz', '%', '%a', '猫%xy'];
  for var Value in ValueList do
    try
      TURI.URLDecode(Value);
    except
      on E: EArgumentException do WriteLn(E.ClassName, ': ', E.Message);
    end;
end.
