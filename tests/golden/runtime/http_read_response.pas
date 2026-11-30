program http_read_response;

// Response framing handles interim, HEAD, 204, 304, CONNECT and EOF responses.
uses System.SysUtils, System.Classes, Puy.Net.Http;

const CRLF = #13#10;

function ReaderFor(const Wire: string): THttpReader;
begin
  Result := THttpReader.Create(TBytesStream.Create(TEncoding.UTF8.GetBytes(Wire)), THttpLimits.ServerDefault);
end;

procedure PrintBody(const Body: TStream);
begin
  var Buffer: TBytes;
  SetLength(Buffer, 19);
  Write('[');
  var N := Body.Read(Buffer, Length(Buffer));
  while N > 0 do
  begin
    Write(TEncoding.UTF8.GetString(Buffer, 0, N));
    N := Body.Read(Buffer, Length(Buffer));
  end;
  WriteLn(']');
end;

procedure Show(const R: THttpReader; const Method: string; OpenBody: Boolean);
begin
  var Head := R.ReadResponseHead;
  WriteLn(Ord(Head.Version), ' ', Head.StatusCode, ' [', Head.ReasonPhrase, '] ', Head.KeepAlive);
  if OpenBody then
    PrintBody(R.OpenResponseBody(Head, Method));
end;

begin
  var DefaultHead := THttpResponseHead.Create;
  WriteLn(Ord(DefaultHead.Version), ' ', DefaultHead.StatusCode, ' [', DefaultHead.ReasonPhrase, '] ', DefaultHead.Headers.Count);
  var R := ReaderFor('HTTP/1.1 100 Continue' + CRLF + CRLF +
    'HTTP/1.1 200' + CRLF + 'Content-Length: 10485761' + CRLF + CRLF +
    'HTTP/1.1 204 ' + CRLF + CRLF + 'HTTP/1.1 304 Cached' + CRLF + 'Content-Length: 5' + CRLF + CRLF +
    'HTTP/1.1 200 Tunnel' + CRLF + CRLF + 'HTTP/1.0 200 café' + CRLF + 'Connection: keep-alive, close' +
    CRLF + CRLF + 'EOF body');
  Show(R, 'GET', False);
  Show(R, 'HEAD', True);
  Show(R, 'GET', False);
  Show(R, 'GET', True);
  Show(R, 'CONNECT', True);
  Show(R, 'GET', True);
  WriteLn(R.ReadResponseHead = nil);
end.
