// puy-test: test-fs, clock=1795178096000000000, random=12345
program HttpFileHandlerCache;

// THttpFileHandler's conditional and range requests (RFC 9110 13, 14): If-None-Match (weak
// comparison, `*`, before If-Modified-Since), If-Modified-Since in the three forms of an
// HTTP-date, a single byte range (206, 416), the ranges that are ignored (several, another unit,
// bad syntax, HEAD), If-Range with a date and with an entity tag, and ranges of a larger file.

uses
  System.SysUtils, System.StrUtils, System.Classes, System.IOUtils, Puy.Net.Sockets, Puy.Net.Http,
  Puy.Net.HttpServer;

type
  // A connection in memory: reads the bytes given to Create, keeps the bytes written.
  TDuplex = class(TStream)
  private
    FInput: TBytesStream;
    FOutput: TBytesStream;
  public
    constructor Create(const Input: string);
    function Read(var Buffer: TBytes; Offset, Count: Integer): Integer; override;
    function Write(const Buffer: TBytes; Offset, Count: Integer): Integer; override;
    function Seek(const Offset: Int64; Origin: TSeekOrigin): Int64; override;
    function Output: string;
  end;

constructor TDuplex.Create(const Input: string);
begin
  inherited Create;
  FInput := TBytesStream.Create(TEncoding.UTF8.GetBytes(Input));
  FOutput := TBytesStream.Create;
end;

function TDuplex.Read(var Buffer: TBytes; Offset, Count: Integer): Integer;
begin
  Result := FInput.Read(Buffer, Offset, Count);
end;

function TDuplex.Write(const Buffer: TBytes; Offset, Count: Integer): Integer;
begin
  Result := FOutput.Write(Buffer, Offset, Count);
end;

function TDuplex.Seek(const Offset: Int64; Origin: TSeekOrigin): Int64;
begin
  raise EStreamError.Create('the stream cannot seek');
end;

function TDuplex.Output: string;
begin
  Result := TEncoding.UTF8.GetString(FOutput.Bytes, 0, FOutput.Size);
end;

function Exchange(const Handler: THttpHandler; const Method, Target, Fields: string): string;
begin
  var Server := THttpServer.Create(Handler);
  var Connection := TDuplex.Create(Method + ' ' + Target + ' HTTP/1.1'#13#10'Host: h'#13#10 +
    Fields + 'Connection: close'#13#10#13#10);
  Server.ServeConnection(Connection, TIPEndPoint.Parse('192.0.2.7:50000'));
  Result := Connection.Output;
end;

function OneLine(const Fields: string): string;
begin
  Result := StringReplace(Fields, #13#10, ' | ', [TReplaceFlag.rfReplaceAll]);
end;

// The whole answer, a line per line.
procedure Show(const Handler: THttpHandler; const Fields: string; const Method: string = 'GET';
  const Target: string = '/hello.txt');
begin
  WriteLn('> ', Method, ' ', Target, ' | ', OneLine(Fields));
  WriteLn(StringReplace(Exchange(Handler, Method, Target, Fields), #13#10, '|'#10,
    [TReplaceFlag.rfReplaceAll]));
  WriteLn('--');
end;

// The status, the Content-Range field and the body of the answer.
procedure Brief(const Handler: THttpHandler; const Fields: string; const Method: string = 'GET';
  const Target: string = '/hello.txt');
begin
  var Text := Exchange(Handler, Method, Target, Fields);
  var Range := '';
  var Rest := Text;
  while Pos(#13#10, Rest) > 0 do
  begin
    var Line := Copy(Rest, 1, Pos(#13#10, Rest) - 1);
    Rest := Copy(Rest, Pos(#13#10, Rest) + 2, Length(Rest));
    if Line = '' then
      Break;
    if StartsStr('Content-Range: ', Line) then
      Range := ' [' + Copy(Line, 16, Length(Line)) + ']';
  end;
  WriteLn(Method, ' ', Target, ' | ', OneLine(Fields), '-> ', Copy(Text, 10, 3), Range, ' "',
    Rest, '"');
end;

procedure Bytes(const Handler: THttpHandler; const Spec: string);
begin
  var Fields := '';
  if Spec <> '' then
    Fields := 'Range: ' + Spec + #13#10;
  var Text := Exchange(Handler, 'GET', '/big.bin', Fields);
  var Body := Copy(Text, Pos(#13#10#13#10, Text) + 4, Length(Text));
  WriteLn('big.bin ', Spec, ' -> ', Copy(Text, 10, 3), ' ', Length(Body), ' bytes ',
    Copy(Body, 1, 3), '...', Copy(Body, Length(Body) - 2, 3));
end;

begin
  TDirectory.CreateDirectory('site');
  TFile.WriteAllText('site/hello.txt', 'hello');
  TFile.SetLastWriteInstant('site/hello.txt', TInstant.Parse('2026-11-20T12:34:56.789Z'));
  TFile.WriteAllText('site/empty.txt', '');
  var Big: TBytes;
  SetLength(Big, 100000);
  for var I := 0 to High(Big) do
    Big[I] := Ord('a') + I mod 26;
  TFile.WriteAllBytes('site/big.bin', Big);

  var Files := THttpFileHandler.Create('site');
  var Tag := 'W/"5-18e9c0f7bfab8f40"';
  var Date := 'Fri, 20 Nov 2026 12:34:56 GMT';

  // If-None-Match: 304 keeps the validators and the length of the file.
  Show(Files, 'If-None-Match: ' + Tag + #13#10);
  Show(Files, 'If-None-Match: ' + Tag + #13#10, 'HEAD');
  Brief(Files, 'If-None-Match: "5-18e9c0f7bfab8f40"'#13#10);
  Brief(Files, 'If-None-Match: "a", ' + Tag + #13#10);
  Brief(Files, 'If-None-Match: "a"'#13#10'If-None-Match: ' + Tag + #13#10);
  Brief(Files, 'If-None-Match: *'#13#10);
  Brief(Files, 'If-None-Match: W/"5-0"'#13#10);
  // If-None-Match decides alone when it is there.
  Brief(Files, 'If-None-Match: "other"'#13#10'If-Modified-Since: ' + Date + #13#10);

  // If-Modified-Since in the three forms of the date (the fraction of a second is dropped).
  Brief(Files, 'If-Modified-Since: ' + Date + #13#10);
  Brief(Files, 'If-Modified-Since: Fri, 20 Nov 2026 12:34:55 GMT'#13#10);
  Brief(Files, 'If-Modified-Since: Sat, 21 Nov 2026 00:00:00 GMT'#13#10);
  Brief(Files, 'If-Modified-Since: Friday, 20-Nov-26 12:34:56 GMT'#13#10);
  Brief(Files, 'If-Modified-Since: Friday, 20-Nov-75 12:34:56 GMT'#13#10);
  Brief(Files, 'If-Modified-Since: Friday, 20-Nov-77 12:34:56 GMT'#13#10);
  Brief(Files, 'If-Modified-Since: Fri Nov 20 12:34:56 2026'#13#10);
  Brief(Files, 'If-Modified-Since: Sun Nov  1 00:00:00 2026'#13#10);
  // Not a date, a date that does not exist, names in the wrong case, two fields: ignored.
  Brief(Files, 'If-Modified-Since: yesterday'#13#10);
  Brief(Files, 'If-Modified-Since: Fri, 31 Nov 2026 12:34:56 GMT'#13#10);
  Brief(Files, 'If-Modified-Since: fri, 20 nov 2026 12:34:56 gmt'#13#10);
  Brief(Files, 'If-Modified-Since: ' + Date + #13#10'If-Modified-Since: ' + Date + #13#10);

  // One range.
  Show(Files, 'Range: bytes=1-3'#13#10);
  var Specs: TArray<string> := ['bytes=0-0', 'bytes=3-', 'bytes=-2', 'bytes=-10', 'bytes=1-100',
    'BYTES=2-2', 'bytes=0-99999999999999999999'];
  for var Spec in Specs do
    Brief(Files, 'Range: ' + Spec + #13#10);
  // Unsatisfiable.
  Show(Files, 'Range: bytes=5-'#13#10);
  Brief(Files, 'Range: bytes=-0'#13#10);
  Brief(Files, 'Range: bytes=99999999999999999999-'#13#10);
  Brief(Files, 'Range: bytes=0-'#13#10, 'GET', '/empty.txt');
  Brief(Files, 'Range: bytes=-1'#13#10, 'GET', '/empty.txt');
  // Ignored: several ranges, another unit, bad syntax, two fields, HEAD.
  Specs := ['bytes=0-1,3-4', 'items=0-1', 'bytes=3-1', 'bytes=x-1', 'bytes=1', 'bytes=--1'];
  for var Spec in Specs do
    Brief(Files, 'Range: ' + Spec + #13#10);
  Brief(Files, 'Range: bytes=0-1'#13#10'Range: bytes=0-1'#13#10);
  Brief(Files, 'Range: bytes=0-1'#13#10, 'HEAD');
  // A 304 comes before the range.
  Brief(Files, 'If-None-Match: ' + Tag + #13#10'Range: bytes=0-1'#13#10);

  // If-Range: only the same date as Last-Modified keeps the range.
  Brief(Files, 'Range: bytes=0-1'#13#10'If-Range: ' + Date + #13#10);
  Brief(Files, 'Range: bytes=0-1'#13#10'If-Range: Friday, 20-Nov-26 12:34:56 GMT'#13#10);
  Brief(Files, 'Range: bytes=0-1'#13#10'If-Range: Fri, 20 Nov 2026 12:34:57 GMT'#13#10);
  Brief(Files, 'Range: bytes=0-1'#13#10'If-Range: ' + Tag + #13#10);
  Brief(Files, 'Range: bytes=0-1'#13#10'If-Range: "5-18e9c0f7bfab8f40"'#13#10);
  Brief(Files, 'Range: bytes=9-'#13#10'If-Range: ' + Tag + #13#10);

  // Ranges of a file larger than one read of the server.
  Bytes(Files, 'bytes=99990-');
  Bytes(Files, 'bytes=10-70009');
  Bytes(Files, 'bytes=-26');
  Bytes(Files, '');
end.
