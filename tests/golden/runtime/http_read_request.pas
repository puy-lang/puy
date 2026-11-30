program http_read_request;

// Request heads consume a single leading CRLF and share buffered bytes with the next head.
uses System.SysUtils, System.Classes, Puy.Net.Http;

const CRLF = #13#10;

procedure Show(const H: THttpRequestHead);
begin
  WriteLn(H.Method, ' ', H.Target, ' ', Ord(H.Version), ' ', H.KeepAlive);
  for var Item in H.Headers do
    WriteLn(Item.Name, '=[', Item.Value, ']');
end;

begin
  Show(THttpRequestHead.Create);
  var A := TEncoding.UTF8.GetBytes(CRLF + 'GET /first?q HTTP/1.1' + CRLF + 'Host: a' + CRLF +
    'X-Text:' + #9 + ' café ');
  var B := TEncoding.UTF8.GetBytes(#9 + CRLF + 'Connection: upgrade' + CRLF + 'connection: clOSE' +
    CRLF + CRLF + 'GET /second HTTP/1.0' + CRLF + 'Connection: upgrade, KEEP-ALIVE' + CRLF + CRLF +
    'GET /last HTTP/1.0' + CRLF + CRLF);
  var Stream := TBytesStream.Create;
  Stream.WriteBuffer(A, Length(A));
  Stream.WriteData(Byte(255));
  Stream.WriteBuffer(B, Length(B));
  Stream.Position := 0;
  var R := THttpReader.Create(Stream, THttpLimits.ServerDefault);
  Show(R.ReadRequestHead);
  Show(R.ReadRequestHead);
  Show(R.ReadRequestHead);
  WriteLn(R.ReadRequestHead = nil);
end.
