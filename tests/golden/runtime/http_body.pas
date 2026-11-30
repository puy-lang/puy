program http_body;

// Reading, discarding and closing bodies preserve the framing of the next message.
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

type
  TFailingBodyStream = class(TBytesStream)
    function Read(var Buffer: TBytes; Offset, Count: Integer): Integer; overload; override;
  end;

function TFailingBodyStream.Read(var Buffer: TBytes; Offset, Count: Integer): Integer;
begin
  if Position = Size then
    raise EReadError.Create('transport read failed');
  Result := inherited Read(Buffer, Offset, Count);
end;

procedure CheckTransportFailure;
begin
  var Wire := 'POST / HTTP/1.1' + CRLF + 'Host: a' + CRLF + 'Content-Length: 1' + CRLF + CRLF;
  var R := THttpReader.Create(TFailingBodyStream.Create(TEncoding.UTF8.GetBytes(Wire)),
    THttpLimits.ServerDefault);
  var Body := R.OpenRequestBody(R.ReadRequestHead);
  var Bytes: TBytes;
  SetLength(Bytes, 1);
  try
    Body.Read(Bytes, 1);
  except
    on E: EReadError do WriteLn('first failure: ', E.ClassName, ': ', E.Message);
  end;
  try
    Body.Read(Bytes, 1);
  except
    on E: Exception do WriteLn('retry read: ', E.ClassName, ': ', E.Message);
  end;
  try
    R.DiscardBody(Body);
  except
    on E: Exception do WriteLn('retry discard: ', E.ClassName, ': ', E.Message);
  end;
end;

procedure TryOpen(const Reader: THttpReader; const Head: THttpRequestHead);
begin
  try
    Reader.OpenRequestBody(Head);
  except
    on E: EInvalidOperation do WriteLn(E.ClassName, ': ', E.Message);
  end;
end;

procedure DiscardFixed(Size: Integer);
begin
  var R := ReaderFor('POST / HTTP/1.1' + CRLF + 'Host: a' + CRLF + 'Content-Length: ' +
    IntToStr(Size) + CRLF + CRLF + StringOfChar('x', Size) + 'GET /next HTTP/1.1' + CRLF +
    'Host: a' + CRLF + CRLF);
  var H := R.ReadRequestHead;
  var B := R.OpenRequestBody(H);
  B.Close;
  var Done := R.DiscardBody(B);
  WriteLn('fixed ', Size, ' ', Done);
  if Done then
    WriteLn(R.ReadRequestHead.Target);
end;

procedure DiscardChunked(Size: Integer);
begin
  var R := ReaderFor('POST / HTTP/1.1' + CRLF + 'Host: a' + CRLF + 'Transfer-Encoding: chunked' +
    CRLF + CRLF + IntToHex(Size, 1) + CRLF + StringOfChar('x', Size) + CRLF + '0' + CRLF +
    'X-Trailer: y' + CRLF + CRLF + 'GET /after HTTP/1.1' + CRLF + 'Host: a' + CRLF + CRLF);
  var Done := R.DiscardBody(R.OpenRequestBody(R.ReadRequestHead));
  WriteLn('chunked ', Size, ' ', Done);
  if Done then
    WriteLn(R.ReadRequestHead.Target);
end;

begin
  var R := ReaderFor('POST / HTTP/1.1' + CRLF + 'Host: x' + CRLF + 'Transfer-Encoding: chunked' +
    CRLF + CRLF + '3;ext=1' + CRLF + 'one' + CRLF + '3' + CRLF + 'two' + CRLF + '0' + CRLF +
    'X-Trailer: yes' + CRLF + CRLF + 'GET /next HTTP/1.1' + CRLF + 'Host: x' + CRLF + CRLF);
  var H := R.ReadRequestHead;
  try
    R.ReadRequestHead;
  except
    on E: EInvalidOperation do WriteLn(E.ClassName, ': ', E.Message);
  end;
  var Body := R.OpenRequestBody(H);
  try
    R.OpenRequestBody(H);
  except
    on E: EInvalidOperation do WriteLn(E.ClassName, ': ', E.Message);
  end;
  PrintBody(Body);
  var Next := R.ReadRequestHead;
  WriteLn(Next.Target);
  TryOpen(R, H);
  TryOpen(R, nil);
  R.OpenRequestBody(Next);
  TryOpen(R, Next);
  WriteLn(Body.CanSeek);
  var Bytes := TEncoding.UTF8.GetBytes('x');
  for var Action := 0 to 5 do
  begin
    try
      case Action of
        0: Body.Write(Bytes, 1);
        1: Body.Seek(0, TSeekOrigin.soBeginning);
        2: WriteLn(Body.Size);
        3: WriteLn(Body.Position);
        4: Body.Size := 1;
        5:
          begin
            Body.Close;
            Body.Read(Bytes, 1);
          end;
      end;
    except
      on E: EStreamError do WriteLn(E.ClassName, ': ', E.Message);
    end;
  end;
  DiscardFixed(262144);
  DiscardFixed(262145);
  DiscardChunked(262144);
  DiscardChunked(262145);
  var EofReader := ReaderFor('HTTP/1.0 200 OK' + CRLF + CRLF + 'bye');
  var EofBody := EofReader.OpenResponseBody(EofReader.ReadResponseHead, 'GET');
  WriteLn(EofReader.DiscardBody(EofBody));
  PrintBody(EofBody);
  WriteLn(EofReader.DiscardBody(EofBody));
  try
    R.DiscardBody(EofBody);
  except
    on E: EArgumentException do WriteLn(E.ClassName, ': ', E.Message);
  end;
  try
    R.DiscardBody(nil);
  except
    on E: EArgumentException do WriteLn(E.ClassName, ': ', E.Message);
  end;
  CheckTransportFailure;
end.
