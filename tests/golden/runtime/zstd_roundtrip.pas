program ZstdRoundtrip;

// Bytes, strings and streams survive a Zstandard round trip; the stream procedures read from the
// input's position to its end and write at the output's position.
uses
  System.Classes, System.SysUtils, Puy.Zstd;

type
  // A source that cannot seek and returns at most 1000 bytes a read
  TPipeSource = class(TBytesStream)
  protected
    function GetCanSeek: Boolean; override;
  public
    function Read(var Buffer: TBytes; Offset, Count: Integer): Integer; overload; override;
  end;

function TPipeSource.GetCanSeek: Boolean;
begin
  Result := False;
end;

function TPipeSource.Read(var Buffer: TBytes; Offset, Count: Integer): Integer;
begin
  if Count > 1000 then
    Count := 1000;
  Result := inherited Read(Buffer, Offset, Count);
end;

function Repeated(Count: Integer): TBytes;
begin
  SetLength(Result, Count);
  for var I := 0 to Count - 1 do
    Result[I] := Byte((I mod 251) xor (I div 4096));
end;

function SameBytes(const A, B: TBytes): Boolean;
begin
  Result := Length(A) = Length(B);
  if Result then
    for var I := 0 to High(A) do
      if A[I] <> B[I] then
        Exit(False);
end;

procedure RoundTrip(const Name: string; const Data: TBytes);
begin
  var Frame: TBytes;
  var Plain: TBytes;
  ZstdCompress(Data, Frame);
  ZstdDecompress(Frame, Plain);
  WriteLn(Name, ': ', Length(Data), ' -> ', Length(Frame) < Length(Data) + 32, ' ',
    SameBytes(Data, Plain));
end;

begin
  WriteLn('default limit: ', ZstdDefaultMaxOutputSize);
  RoundTrip('empty', nil);
  RoundTrip('short', TEncoding.UTF8.GetBytes('hello, zstd'));
  var Large := Repeated(1024 * 1024);
  var Frame: TBytes;
  ZstdCompress(Large, Frame);
  WriteLn('1 MiB shrinks: ', Length(Frame) < Length(Large) div 10);
  RoundTrip('1 MiB', Large);

  WriteLn(ZstdDecompressStr(ZstdCompressStr('日本語と English')));
  WriteLn('[', ZstdDecompressStr(ZstdCompressStr('')), ']');

  // The input is read from its position; the output is written at its position
  var Source := TBytesStream.Create(TEncoding.UTF8.GetBytes('skip:stream data'));
  Source.Position := 5;
  var Compressed := TMemoryStream.Create;
  Compressed.WriteData(Byte(7));
  ZstdCompressStream(Source, Compressed);
  WriteLn('input at end: ', Source.Position = Source.Size);
  Compressed.Position := 1;
  var Sink := TMemoryStream.Create;
  Sink.WriteData(Byte(65));
  ZstdDecompressStream(Compressed, Sink);
  WriteLn('compressed at end: ', Compressed.Position = Compressed.Size);
  WriteLn(TEncoding.UTF8.GetString(Sink.ToBytes));

  // An empty rest of the input compresses to a frame of no bytes
  var Empty := TMemoryStream.Create;
  var EmptyFrame := TMemoryStream.Create;
  ZstdCompressStream(Empty, EmptyFrame);
  EmptyFrame.Position := 0;
  var EmptyPlain := TMemoryStream.Create;
  ZstdDecompressStream(EmptyFrame, EmptyPlain);
  WriteLn('empty stream: ', EmptyFrame.Size > 0, ' ', EmptyPlain.Size);

  // A source that cannot seek is read in chunks to its end
  var PipeFrame := TMemoryStream.Create;
  ZstdCompressStream(TPipeSource.Create(Large), PipeFrame);
  var PipePlain := TMemoryStream.Create;
  ZstdDecompressStream(TPipeSource.Create(PipeFrame.ToBytes), PipePlain);
  WriteLn('pipe: ', SameBytes(Large, PipePlain.ToBytes));
end.
