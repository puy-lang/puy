program http_reject_chunks;

// Chunk boundaries, sizes and premature EOF yield protocol errors.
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
const Chunked = Start + 'Transfer-Encoding: chunked' + CRLF + CRLF;

begin
  Check('hex', Chunked + 'zz' + CRLF);
  Check('empty', Chunked + CRLF);
  Check('too large', Chunked + 'ffffffffffffffffff' + CRLF);
  Check('line limit', Chunked + '1;' + StringOfChar('x', 4095) + CRLF);
  Check('chunk delimiter', Chunked + '1' + CRLF + 'xy' + CRLF);
  Check('missing chunk delimiter', Chunked + '1' + CRLF + 'x');
  Check('partial chunk delimiter', Chunked + '1' + CRLF + 'x' + #13);
  Check('chunk EOF', Chunked + '1' + CRLF + 'x' + CRLF);
  Check('chunk size partial CRLF', Chunked + '5' + #13);
  Check('trailer EOF', Chunked + '0' + CRLF + 'Trailer: partial');
  Check('bad trailer', Chunked + '0' + CRLF + 'Trailer : x' + CRLF + CRLF);
  Check('fixed EOF', Start + 'Content-Length: 5' + CRLF + CRLF + 'abc');
end.
