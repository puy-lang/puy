program http_limits;

// Every byte and header limit is inclusive and framing limits precede body delivery.
uses System.SysUtils, System.Classes, Puy.Net.Http;

const CRLF = #13#10;
const Request = 'GET / HTTP/1.1' + CRLF + 'Host: a' + CRLF + CRLF;
const Fixed = 'GET / HTTP/1.1' + CRLF + 'Host: a' + CRLF + 'Content-Length: 3' + CRLF + CRLF + 'abc';
const Chunked = 'GET / HTTP/1.1' + CRLF + 'Host: a' + CRLF + 'Transfer-Encoding: chunked' +
  CRLF + CRLF + '3;x' + CRLF + 'abc' + CRLF + '0' + CRLF + CRLF;
const UntilClose = 'HTTP/1.0 200 OK' + CRLF + CRLF + 'abc';

procedure Check(const LabelText, Wire: string; Limits: THttpLimits; Response: Boolean = False);
begin
  Write(LabelText, ': ');
  var Stage := 'head';
  try
    var Reader := THttpReader.Create(TBytesStream.Create(TEncoding.UTF8.GetBytes(Wire)), Limits);
    var Body: TStream;
    if Response then
    begin
      var Head := Reader.ReadResponseHead;
      Stage := 'open';
      Body := Reader.OpenResponseBody(Head, 'GET');
    end
    else
    begin
      var Head := Reader.ReadRequestHead;
      Stage := 'open';
      Body := Reader.OpenRequestBody(Head);
    end;
    Stage := 'read';
    var Bytes: TBytes;
    SetLength(Bytes, 8);
    while Body.Read(Bytes, Length(Bytes)) > 0 do
    begin
    end;
    WriteLn('ok');
  except
    on E: EHttpProtocolError do WriteLn(Stage, ': ', E.ClassName, ' ', E.StatusCode, ' ', E.Message);
  end;
end;

begin
  for var Delta := 0 to 1 do
  begin
    var L := THttpLimits.ServerDefault;
    L.MaxStartLine := 14 - Delta;
    Check('start line', CRLF + Request, L);
    L := THttpLimits.ServerDefault;
    L.MaxHeaderLine := 7 - Delta;
    Check('header line', Request, L);
    L := THttpLimits.ServerDefault;
    L.MaxHeaderBytes := 27 - Delta;
    Check('header bytes', Request, L);
    L := THttpLimits.ServerDefault;
    L.MaxHeaderCount := 2 - Delta;
    Check('header count', 'GET / HTTP/1.1' + CRLF + 'Host: a' + CRLF + 'A: b' + CRLF + CRLF, L);
    L := THttpLimits.ServerDefault;
    L.MaxChunkLine := 3 - Delta;
    Check('chunk size line', Chunked, L);
    L := THttpLimits.ServerDefault;
    L.MaxBodySize := 3 - Delta;
    Check('fixed body', Fixed, L);
    Check('chunked body', Chunked, L);
    Check('close body', UntilClose, L, True);
    L := THttpLimits.ServerDefault;
    L.MaxHeaderCount := 3 - Delta;
    Check('trailer count', Copy(Chunked, 1, Length(Chunked) - 2) + 'A: a' + CRLF + 'B: b' +
      CRLF + 'C: c' + CRLF + CRLF, L);
  end;
  var L := THttpLimits.ServerDefault;
  var WithTrailer := Copy(Chunked, 1, Length(Chunked) - 2) + 'X-Trailer: ' +
    StringOfChar('x', 65) + CRLF + CRLF;
  L.MaxHeaderLine := 76;
  L.MaxHeaderBytes := 80;
  Check('trailer bytes and line', WithTrailer, L);
  L.MaxHeaderBytes := 79;
  Check('trailer bytes', WithTrailer, L);
  L.MaxHeaderLine := 75;
  Check('trailer line before total', WithTrailer, L);
  L := THttpLimits.ServerDefault;
  L.MaxStartLine := 13;
  L.MaxHeaderBytes := 1;
  Check('line before total', Request, L);
end.
