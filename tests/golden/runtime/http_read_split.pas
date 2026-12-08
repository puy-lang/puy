program http_read_split;

// A head, a chunk size line and trailers that arrive a few bytes at a time read as they do in
// one piece; a head larger than the reader's first buffer keeps the bytes after it; a broken
// line is reported as soon as it is complete, before the reader asks the stream for more.
uses System.SysUtils, System.Classes, Puy.Net.Http;

const CRLF = #13#10;

type
  // Gives at most Step bytes per read; after the last byte, raises when Stall is set (the
  // peer has sent nothing more yet), or returns 0.
  TTrickle = class(TStream)
  private
    FData: TBytes;
    FPos: Integer;
    FStep: Integer;
    FStall: Boolean;
  public
    constructor Create(const Wire: string; Step: Integer; Stall: Boolean = False);
    function Read(var Buffer: TBytes; Offset, Count: Integer): Integer; overload; override;
    function Write(const Buffer: TBytes; Offset, Count: Integer): Integer; overload; override;
    function Seek(const Offset: Int64; Origin: TSeekOrigin): Int64; override;
  end;

constructor TTrickle.Create(const Wire: string; Step: Integer; Stall: Boolean);
begin
  inherited Create;
  FData := TEncoding.UTF8.GetBytes(Wire);
  FStep := Step;
  FStall := Stall;
end;

function TTrickle.Read(var Buffer: TBytes; Offset, Count: Integer): Integer;
begin
  if (FPos = Length(FData)) and FStall then
    raise EStreamError.Create('the reader asked for more');
  Result := 0;
  while (Result < Count) and (Result < FStep) and (FPos < Length(FData)) do
  begin
    Buffer[Offset + Result] := FData[FPos];
    Inc(Result);
    Inc(FPos);
  end;
end;

function TTrickle.Write(const Buffer: TBytes; Offset, Count: Integer): Integer;
begin
  raise EStreamError.Create('read-only');
end;

function TTrickle.Seek(const Offset: Int64; Origin: TSeekOrigin): Int64;
begin
  raise EStreamError.Create('cannot seek');
end;

function ReadBody(const Body: TStream): string;
begin
  var Bytes: TBytes;
  SetLength(Bytes, 5);
  Result := '';
  var Count := Body.Read(Bytes, Length(Bytes));
  while Count > 0 do
  begin
    Result := Result + TEncoding.UTF8.GetString(Bytes, 0, Count);
    Count := Body.Read(Bytes, Length(Bytes));
  end;
end;

// Reads every request of Wire, Step bytes at a time, and prints one line per request.
procedure Requests(const LabelText, Wire: string; Step: Integer; Limits: THttpLimits);
begin
  Write(LabelText, ' (', Step, '):');
  try
    var Reader := THttpReader.Create(TTrickle.Create(Wire, Step), Limits);
    var Head := Reader.ReadRequestHead;
    while Head <> nil do
    begin
      Write(' ', Head.Method, ' ', Head.Target, ' [');
      for var Header in Head.Headers do
        Write(Header.Name, '=', Length(Header.Value), ';');
      Write('] "', ReadBody(Reader.OpenRequestBody(Head)), '"');
      Head := Reader.ReadRequestHead;
    end;
    WriteLn(' end');
  except
    on E: Exception do WriteLn(' ', E.ClassName, ' ', E.Message);
  end;
end;

// Reads one request from Wire, Step bytes at a time, with a stream that raises after Wire.
procedure Stalled(const LabelText, Wire: string; Step: Integer; Limits: THttpLimits);
begin
  Write(LabelText, ': ');
  try
    var Reader := THttpReader.Create(TTrickle.Create(Wire, Step, True), Limits);
    var Head := Reader.ReadRequestHead;
    WriteLn(ReadBody(Reader.OpenRequestBody(Head)));
  except
    on E: EHttpProtocolError do WriteLn(E.ClassName, ' ', E.StatusCode, ' ', E.Message);
    on E: Exception do WriteLn(E.ClassName, ' ', E.Message);
  end;
end;

const
  Browser = 'GET /articles?page=2 HTTP/1.1' + CRLF + 'Host: www.example.com' + CRLF +
    'User-Agent: Mozilla/5.0 (X11; Linux x86_64)' + CRLF + 'Accept: text/html,*/*;q=0.8' + CRLF +
    'Accept-Language: ja,en;q=0.5' + CRLF + 'Cookie: a=1; b=2' + CRLF + CRLF;
  Posted = 'POST /p HTTP/1.1' + CRLF + 'Host: a' + CRLF + 'Content-Length: 3' + CRLF + CRLF + 'abc';
  Chunked = 'POST /c HTTP/1.1' + CRLF + 'Host: a' + CRLF + 'Transfer-Encoding: chunked' + CRLF +
    CRLF + '3;x=1' + CRLF + 'abc' + CRLF + '2' + CRLF + 'de' + CRLF + '0' + CRLF + 'T: v' + CRLF +
    CRLF;

begin
  var L := THttpLimits.ServerDefault;
  var Steps: TArray<Integer> := [1, 2, 7, 1000];
  for var Step in Steps do
    Requests('pipelined', Browser + Posted + Chunked + CRLF + Browser, Step, L);
  var Big := 'GET /big HTTP/1.1' + CRLF + 'Host: a' + CRLF;
  for var I := 1 to 3 do
    Big := Big + 'X-Big-' + IntToStr(I) + ': ' + StringOfChar('v', 8000) + CRLF;
  Big := Big + 'Content-Length: 4' + CRLF + CRLF + 'tail';
  Requests('larger than the buffer', Big + Posted, 4096, L);
  Requests('larger than the buffer', Big + Posted, 50000, L);

  Stalled('complete', Posted, 1, L);
  Stalled('bad request line', 'GET  / HTTP/1.1' + CRLF, 1, L);
  Stalled('bad header line', 'GET / HTTP/1.1' + CRLF + 'X(: y' + CRLF, 3, L);
  Stalled('bare CR', 'GET / HTTP/1.1' + CRLF + 'X: y' + #13 + 'z', 1, L);
  Stalled('bare LF', 'GET / HTTP/1.1' + #10, 100, L);
  Stalled('unsupported version', 'GET / HTTP/2.0' + CRLF, 4, L);
  L.MaxHeaderLine := 10;
  Stalled('header line too long', 'GET / HTTP/1.1' + CRLF + StringOfChar('A', 11), 2, L);
  Stalled('header line at the limit', 'GET / HTTP/1.1' + CRLF + StringOfChar('A', 10), 2, L);
  L := THttpLimits.ServerDefault;
  L.MaxHeaderBytes := 30;
  Stalled('head too large', 'GET / HTTP/1.1' + CRLF + 'Host: a' + CRLF + 'B: c' + CRLF, 1, L);
  L := THttpLimits.ServerDefault;
  L.MaxHeaderCount := 1;
  Stalled('too many headers', 'GET / HTTP/1.1' + CRLF + 'Host: a' + CRLF + 'B: c' + CRLF, 1, L);
  L := THttpLimits.ServerDefault;
  Stalled('bad chunk size', Copy(Chunked, 1, Pos('3;', Chunked) - 1) + 'g' + CRLF, 1, L);
  Stalled('chunk ending', Copy(Chunked, 1, Pos('abc', Chunked) + 2) + 'x', 1, L);
  Stalled('trailer line', Copy(Chunked, 1, Pos('T: v', Chunked) - 1) + ' T: v' + CRLF, 1, L);

  // The stream ends in the middle: the error depends on where
  Requests('empty', '', 1, L);
  Requests('one empty line', CRLF, 1, L);
  Requests('head', 'GET / HTTP/1.1' + CRLF + 'Host', 1, L);
  Requests('CR', 'GET / HTTP/1.1' + #13, 1, L);
  Requests('chunk data', Copy(Chunked, 1, Pos('abc', Chunked) + 2), 1, L);
  Requests('chunk CR', Copy(Chunked, 1, Pos('abc', Chunked) + 3), 1, L);
  Requests('chunk line', Copy(Chunked, 1, Pos('abc', Chunked) + 5), 1, L);
  Requests('trailers', Copy(Chunked, 1, Length(Chunked) - 2), 1, L);

  Write('response (1): ');
  var Reader := THttpReader.Create(TTrickle.Create('HTTP/1.1 404 Not Found' + CRLF +
    'Content-Length: 2' + CRLF + CRLF + 'no', 1), THttpLimits.ClientDefault);
  var Head := Reader.ReadResponseHead;
  WriteLn(Head.StatusCode, ' ', Head.ReasonPhrase, ' ', Head.Headers.Count, ' "',
    ReadBody(Reader.OpenResponseBody(Head, 'GET')), '"');
end.
