program http_reject_framing;

// Framing validation rejects ambiguous or unsupported input in the specified order.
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

const Start = 'POST / HTTP/1.1' + CRLF + 'Host: example.test' + CRLF;

begin
  Check('both', Start + 'Content-Length: 5' + CRLF + 'Transfer-Encoding: chunked' + CRLF + CRLF);
  Check('duplicate', Start + 'Content-Length: 5' + CRLF + 'content-length: 5' + CRLF + CRLF);
  Check('joined', Start + 'Content-Length: 5, 5' + CRLF + CRLF);
  Check('non-digit', Start + 'Content-Length: +5' + CRLF + CRLF);
  Check('int64 overflow', Start + 'Content-Length: 9223372036854775808' + CRLF + CRLF);
  Check('gzip', Start + 'Transfer-Encoding: gzip' + CRLF + CRLF);
  Check('gzip chunked', Start + 'Transfer-Encoding: gzip, chunked' + CRLF + CRLF);
  Check('repeated chunked', Start + 'Transfer-Encoding: chunked, CHUNKED' + CRLF + CRLF);
  Check('empty', Start + 'Transfer-Encoding: , ,' + CRLF + CRLF);
  Check('http 1.0', 'POST / HTTP/1.0' + CRLF + 'Transfer-Encoding: chunked' + CRLF + CRLF);
  Check('order', Start + 'Content-Length: bad' + CRLF + 'Transfer-Encoding: gzip' + CRLF + CRLF);
  Check('split', Start + 'Transfer-Encoding: ,' + CRLF + 'Transfer-Encoding: , ChUnKeD, ' +
    CRLF + CRLF + '0' + CRLF + CRLF);
end.
