program http_read_parts;

// The parts of a parsed head keep their places when some of them are not ASCII or are 255
// characters or longer: surrogate pairs, invalid bytes and long parts in the start line and in
// the header values, followed by more headers.
uses System.SysUtils, System.Classes, Puy.Net.Http;

const CRLF = #13#10;

function Reader(const Text: string; Invalid: Boolean): THttpReader;
begin
  var Bytes := TEncoding.UTF8.GetBytes(Text);
  var Stream := TBytesStream.Create;
  Stream.WriteBuffer(Bytes, Length(Bytes));
  if Invalid then
  begin
    // A header whose value ends in a byte that is not UTF-8, then one more header
    var Tail := TEncoding.UTF8.GetBytes('X-Bad: a');
    Stream.WriteBuffer(Tail, Length(Tail));
    Stream.WriteData(Byte($E3));
    Stream.WriteData(Byte($81));
    Tail := TEncoding.UTF8.GetBytes(CRLF + 'X-After: ok' + CRLF + CRLF);
    Stream.WriteBuffer(Tail, Length(Tail));
  end;
  Stream.Position := 0;
  Result := THttpReader.Create(Stream, THttpLimits.ServerDefault);
end;

procedure ShowHeaders(const Headers: THttpHeaders; const Long: string);
begin
  for var Item in Headers do
    if Item.Value = Long then
      WriteLn(Item.Name, '=<long> ', Length(Item.Value))
    else
      WriteLn(Item.Name, '=[', Item.Value, '] ', Length(Item.Value));
end;

begin
  var Long := StringOfChar('é', 254) + '😀';
  var Path := '/' + StringOfChar('p', 300);
  var R := Reader('GET ' + Path + ' HTTP/1.1' + CRLF + 'Host: a' + CRLF + 'X-Emoji: 😀 ok' + CRLF +
    'X-Long:  ' + Long + ' ' + CRLF + 'X-' + StringOfChar('n', 260) + ': short' + CRLF +
    'X-Empty:' + CRLF, True);
  var Request := R.ReadRequestHead;
  WriteLn(Request.Method, ' ', Length(Request.Target), ' ', Request.Target = Path);
  ShowHeaders(Request.Headers, Long);

  R := Reader('HTTP/1.1 200 ' + Long + CRLF + 'X-Kana: かな' + CRLF + CRLF, False);
  var Response := R.ReadResponseHead;
  WriteLn(Response.StatusCode, ' ', Length(Response.ReasonPhrase), ' ', Response.ReasonPhrase = Long);
  ShowHeaders(Response.Headers, Long);

  R := Reader('HTTP/1.1 204' + CRLF + 'X-A: 1' + CRLF + CRLF, False);
  Response := R.ReadResponseHead;
  WriteLn(Response.StatusCode, ' [', Response.ReasonPhrase, ']');
  ShowHeaders(Response.Headers, Long);
end.
