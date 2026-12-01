program NetEncodingUrlHtml;

// URL and form escaping use UTF-8. HTML decoding preserves unknown or invalid entities.
uses
  System.NetEncoding, System.SysUtils;

procedure ShowUrlError(const Input: string);
begin
  try
    WriteLn(TNetEncoding.URL.Decode(Input));
  except
    on E: EEncodingError do
      WriteLn(E.ClassName, ': ', E.Message);
  end;
end;

begin
  var URL := TNetEncoding.URL;
  var Form := TURLEncoding(URL);
  WriteLn(URL = TNetEncoding.URL, ' ', TNetEncoding.HTML = TNetEncoding.HTML);
  WriteLn(URL.Encode('AZaz09-._~'));
  WriteLn(URL.Encode('café +/?#&=~'));
  WriteLn(Form.EncodeForm('café +/?#&=~'));
  WriteLn(URL.Decode('caf%c3%a9+%2b'));
  WriteLn(Form.DecodeForm('caf%c3%a9+%2b'));
  WriteLn(URL.Decode('%FF') = #$FFFD);
  var Raw := URL.DecodeStringToBytes('%FF');
  WriteLn(Raw[0]);
  ShowUrlError('x%');
  ShowUrlError('%A');
  ShowUrlError('%G0');
  ShowUrlError('é%');

  var HTML := TNetEncoding.HTML;
  var Escaped := HTML.Encode('café <>&"''');
  WriteLn(Escaped);
  WriteLn(HTML.Decode(Escaped + ' &apos;'));
  WriteLn(HTML.Decode('&#233; &#xE9; &#XE9; &#128512; &#x1F600;'));
  WriteLn(HTML.Decode('&unknown; &lt &#9 &#x; &#; &#X-1;'));
  WriteLn(HTML.Decode('&#1114112; &#xD800; &#99999999999999999999;'));
  WriteLn(HTML.Decode('&#00000000000000000000065; &amp;lt; &broken&lt;'));
  var HtmlBytes: TBytes := [$FF, Ord('&')];
  var RoundTrip := HTML.Decode(HTML.Encode(HtmlBytes));
  WriteLn(RoundTrip[0], ' ', RoundTrip[1]);
end.
