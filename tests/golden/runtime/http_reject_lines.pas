program http_reject_lines;

// CRLF, token names and value bytes are validated on every header line.
uses System.SysUtils, System.Classes, Puy.Net.Http;

const CRLF = #13#10;

procedure Check(const LabelText, Wire: string);
begin
  Write(LabelText, ': ');
  try
    var R := THttpReader.Create(TBytesStream.Create(TEncoding.UTF8.GetBytes(Wire)), THttpLimits.ServerDefault);
    var H := R.ReadRequestHead;
    if H <> nil then
    begin
      var Body := R.OpenRequestBody(H);
      var Bytes: TBytes;
      SetLength(Bytes, 16);
      while Body.Read(Bytes, Length(Bytes)) > 0 do
      begin
      end;
    end;
    WriteLn('ok');
  except
    on E: EHttpProtocolError do WriteLn(E.ClassName, ' ', E.StatusCode, ' ', E.Message);
  end;
end;

const Start = 'GET / HTTP/1.1' + CRLF;

begin
  Check('fold', Start + #9 + 'X-Foo: x' + CRLF + CRLF);
  Check('before colon', Start + 'X-Foo : x' + CRLF + CRLF);
  Check('token', Start + 'X(Foo): x' + CRLF + CRLF);
  Check('colon missing', Start + 'X-Foo x' + CRLF + CRLF);
  Check('empty name', Start + ': x' + CRLF + CRLF);
  Check('bare LF', Start + 'X-Foo: x' + #10 + CRLF);
  Check('bare CR', Start + 'X-Foo: x' + #13 + 'x' + CRLF);
  Check('NUL', Start + 'X-Foo: x' + #0 + CRLF + CRLF);
  Check('DEL', Start + 'X-Foo: x' + #127 + CRLF + CRLF);
  Check('line control', 'GET /' + #9 + ' HTTP/1.1' + CRLF + CRLF);
  Check('double space', 'GET  / HTTP/1.1' + CRLF + CRLF);
  Check('two blank lines', CRLF + CRLF + Start + CRLF);
end.
