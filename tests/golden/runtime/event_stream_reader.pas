program EventStreamReader;

// TEventStreamReader parses the event stream format: line ends (CR LF, CR, LF, also split
// across reads), the byte order mark, comments, fields with and without a colon, the space
// after it, unknown fields, data lines joined, event types, IDs (NUL ignored), retry (digits
// only), events without data, an event cut off by the end, the limits, and the enumerator.
uses
  System.SysUtils, System.Classes, Puy.Net.EventStream;

type
  // Gives its bytes one at a time, so that every line end is split across reads
  TTrickleStream = class(TStream)
  private
    FBytes: TBytes;
    FAt: Integer;
  public
    constructor Create(const Text: string);
    function Read(var Buffer: TBytes; Offset, Count: Integer): Integer; override;
    function Write(const Buffer: TBytes; Offset, Count: Integer): Integer; override;
    function Seek(const Offset: Int64; Origin: TSeekOrigin): Int64; override;
  end;

constructor TTrickleStream.Create(const Text: string);
begin
  inherited Create;
  FBytes := TEncoding.UTF8.GetBytes(Text);
end;

function TTrickleStream.Read(var Buffer: TBytes; Offset, Count: Integer): Integer;
begin
  Result := 0;
  if (Count > 0) and (FAt < Length(FBytes)) then
  begin
    Buffer[Offset] := FBytes[FAt];
    Inc(FAt);
    Result := 1;
  end;
end;

function TTrickleStream.Write(const Buffer: TBytes; Offset, Count: Integer): Integer;
begin
  Result := 0;
end;

function TTrickleStream.Seek(const Offset: Int64; Origin: TSeekOrigin): Int64;
begin
  Result := 0;
end;

function Show(const S: string): string;
begin
  Result := S.Replace(#10, '\n');
end;

procedure ReadAll(const Reader: TEventStreamReader);
begin
  var E: TServerSentEvent;
  while Reader.Next(E) do
    WriteLn('  event=', E.Event, ' data=', Show(E.Data), ' id=', E.Id, ' retry=', E.Retry);
  WriteLn('  end; LastEventId=', Reader.LastEventId, ' Retry=', Reader.Retry);
end;

procedure Parse(const Title, Text: string);
begin
  WriteLn(Title);
  ReadAll(TEventStreamReader.Create(TBytesStream.Create(TEncoding.UTF8.GetBytes(Text))));
end;

procedure ParseBytes(const Title: string; const Bytes: TBytes);
begin
  WriteLn(Title);
  ReadAll(TEventStreamReader.Create(TBytesStream.Create(Bytes)));
end;

begin
  Parse('-- LF, CR LF and CR', 'data: a'#10#10'data: b'#13#10#13#10'data: c'#13#13);
  WriteLn('-- line ends split across reads');
  ReadAll(TEventStreamReader.Create(TTrickleStream.Create(
    'data: a'#13#10'data: b'#13#13#10'data: c'#13#10#13#10)));
  Parse('-- a CR LF is one line end, a LF CR is two', 'data: a'#10#13'data: b'#13#10#13#10);
  ParseBytes('-- the byte order mark',
    [$EF, $BB, $BF, Ord('d'), Ord('a'), Ord('t'), Ord('a'), Ord(':'), Ord('x'), 10, 10]);
  ParseBytes('-- a second byte order mark is part of the field name',
    [$EF, $BB, $BF, $EF, $BB, $BF, Ord('d'), Ord('a'), Ord('t'), Ord('a'), Ord(':'), Ord('x'), 10,
     10]);
  Parse('-- comments and unknown fields',
    ': a comment'#10':'#10'data: kept'#10'Data: other case'#10'foo: bar'#10#10);
  Parse('-- the space after the colon',
    'data:none'#10'data: one'#10'data:  two'#10'data'#10'data:'#10#10);
  Parse('-- the event type and the default',
    'event: first'#10'data: 1'#10#10'data: 2'#10#10'event'#10'data: 3'#10#10);
  Parse('-- IDs carry over; a NUL is ignored; an empty one resets',
    'id: 1'#10'data: a'#10#10'data: b'#10#10'id: 2'#0#10'data: c'#10#10'id'#10'data: d'#10#10);
  Parse('-- an ID without data still counts', 'id: 9'#10#10'data: after'#10#10);
  Parse('-- retry',
    'retry: 100'#10'data: a'#10#10'data: b'#10#10'retry: 1x'#10'retry: -5'#10'retry:'#10 +
        'retry: 99999999999'#10'data: c'#10#10'retry: 200'#10#10);
  Parse('-- an event type without data is dropped with the event',
    'event: lost'#10#10'data: plain'#10#10);
  Parse('-- an event cut off at the end', 'data: whole'#10#10'data: cut'#10);
  Parse('-- a line cut off at the end', 'data: whole'#10#10'data: cut');
  ParseBytes('-- malformed UTF-8', [Ord('d'), Ord('a'), Ord('t'), Ord('a'), Ord(':'), $FF, 10, 10]);
  Parse('-- empty stream', '');

  WriteLn('-- the enumerator');
  var Reader := TEventStreamReader.Create(TBytesStream.Create(TEncoding.UTF8.GetBytes(
    'data: x'#10#10'event: e'#10'data: y'#10#10)));
  for var E in Reader do
    WriteLn('  ', E.Event, ': ', E.Data);
  var Last: TServerSentEvent;
  WriteLn('  after the end: ', Reader.Next(Last), ', retry ', Last.Retry);

  WriteLn('-- MaxLineSize');
  Reader := TEventStreamReader.Create(TBytesStream.Create(TEncoding.UTF8.GetBytes(
    'data: 12345'#10#10'data: 123456'#10#10)));
  WriteLn('  default ', Reader.MaxLineSize);
  Reader.MaxLineSize := 11;
  try
    ReadAll(Reader);
  except
    on E: EEventStreamError do
      WriteLn('  ', E.ClassName, ': ', E.Message);
  end;
  try
    ReadAll(Reader);
  except
    on E: EEventStreamError do
      WriteLn('  again: ', E.Message);
  end;
  WriteLn('-- a long line split across reads');
  Reader := TEventStreamReader.Create(TTrickleStream.Create('data: 123456'#10#10));
  Reader.MaxLineSize := 11;
  try
    ReadAll(Reader);
  except
    on E: EEventStreamError do
      WriteLn('  ', E.Message);
  end;

  WriteLn('-- MaxEventSize');
  Reader := TEventStreamReader.Create(TBytesStream.Create(TEncoding.UTF8.GetBytes(
    'data: 1234'#10'data: 5'#10#10'data: 1234'#10'data: 56'#10#10)));
  WriteLn('  default ', Reader.MaxEventSize);
  // 4 + 1 (the line feed between the lines) + 1
  Reader.MaxEventSize := 6;
  try
    ReadAll(Reader);
  except
    on E: EEventStreamError do
      WriteLn('  ', E.Message);
  end;

  WriteLn('-- argument checks');
  try
    TEventStreamReader.Create(nil);
  except
    on E: EArgumentNilException do
      WriteLn('  ', E.ClassName, ': ', E.Message);
  end;
  Reader := TEventStreamReader.Create(TBytesStream.Create(nil));
  try
    Reader.MaxLineSize := 0;
  except
    on E: EArgumentOutOfRangeException do
      WriteLn('  ', E.ClassName, ': ', E.Message);
  end;
  try
    Reader.MaxEventSize := 0;
  except
    on E: EArgumentOutOfRangeException do
      WriteLn('  ', E.ClassName, ': ', E.Message);
  end;
end.
