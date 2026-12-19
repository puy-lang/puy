program http_take_buffered;

// THttpReader.TakeBuffered hands over the bytes read ahead of the last head (the frames after a
// 101 answer), empties the buffer, and refuses while the body of the last message is unread.
uses System.SysUtils, System.Classes, Puy.Net.Http;

function Reader(const Text: string): THttpReader;
begin
  Result := THttpReader.Create(TBytesStream.Create(TEncoding.UTF8.GetBytes(Text)), THttpLimits.ClientDefault);
end;

procedure Show(const Bytes: TBytes);
begin
  WriteLn(Length(Bytes), ' [', TEncoding.UTF8.GetString(Bytes), ']');
end;

begin
  var R := Reader('HTTP/1.1 101 Switching Protocols'#13#10'Upgrade: websocket'#13#10#13#10'first frames');
  WriteLn(R.ReadResponseHead.StatusCode);
  Show(R.TakeBuffered);
  Show(R.TakeBuffered);

  R := Reader('HTTP/1.1 101 Switching Protocols'#13#10#13#10);
  R.ReadResponseHead;
  Show(R.TakeBuffered);

  // What was read ahead may hold a whole next message.
  R := Reader('HTTP/1.1 204 No Content'#13#10#13#10'HTTP/1.1 204 No Content'#13#10'X-Next: 1'#13#10#13#10);
  R.ReadResponseHead;
  var Rest := R.TakeBuffered;
  WriteLn(Length(Rest));
  R := THttpReader.Create(TBytesStream.Create(Rest), THttpLimits.ClientDefault);
  WriteLn(R.ReadResponseHead.Headers.Value('X-Next'));

  R := Reader('HTTP/1.1 200 OK'#13#10'Content-Length: 3'#13#10#13#10'abcrest');
  var Head := R.ReadResponseHead;
  try
    R.TakeBuffered;
  except
    on E: EInvalidOperation do
      WriteLn(E.ClassName, ': ', E.Message);
  end;
  var Body := R.OpenResponseBody(Head, 'GET');
  WriteLn(R.DiscardBody(Body));
  Show(R.TakeBuffered);
end.
