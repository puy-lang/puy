unit System.ZLib;

interface

uses
  System.Classes,
  System.SysUtils,
  System.ZLib.Native;

type
  /// How much time to spend on a smaller result. `zcNone` stores the data without compressing it.
  TZCompressionLevel = (zcNone, zcFastest, zcDefault, zcMax);
  /// The parent of the exceptions of this unit.
  EZLibError = class(Exception);
  /// Reading from a compression stream, which can only be written.
  EZCompressionError = class(EZLibError);
  /// Data that is damaged, cut short or in another format, or writing to a decompression stream.
  EZDecompressionError = class(EZLibError);

{$I System.ZLib/Streams.Interface.inc}

/// Compresses `InBuffer` in the zlib format. The bytes may differ from those of other programs and
/// of other versions of Puy.
///
/// ```pascal
/// uses System.SysUtils, System.ZLib;
///
/// var Small := ZCompressStr(StringOfChar('a', 1000));
/// WriteLn(Length(Small) < 50);            // => TRUE
/// WriteLn(Length(ZDecompressStr(Small))); // => 1000
/// ```
procedure ZCompress(
  const InBuffer: TBytes;
  out OutBuffer: TBytes;
  Level: TZCompressionLevel = TZCompressionLevel.zcDefault
);
/// Expands data in the zlib format; bytes after its end are ignored. For gzip and raw DEFLATE, use
/// `TZDecompressionStream`. The result may be far larger than the input: read data you do not trust
/// from a stream, with a limit. Raises `EZDecompressionError` when it is damaged or cut short.
procedure ZDecompress(const InBuffer: TBytes; out OutBuffer: TBytes);
/// Compresses the UTF-8 bytes of `S` in the zlib format.
function ZCompressStr(
  const S: string;
  Level: TZCompressionLevel = TZCompressionLevel.zcDefault
): TBytes;
/// Expands data in the zlib format that holds UTF-8 text. Raises `EZDecompressionError` when it is
/// damaged or cut short.
function ZDecompressStr(const B: TBytes): string;
/// Compresses what is left of `InStream`, from its position on, and writes it to `OutStream` in the
/// zlib format. Neither stream is closed or moved back.
procedure ZCompressStream(
  InStream, OutStream: TStream;
  Level: TZCompressionLevel = TZCompressionLevel.zcDefault
);
/// Expands the data in the zlib format from the position of `InStream` on, and writes it to
/// `OutStream`. Neither stream is closed or moved back. Raises `EZDecompressionError` when it is
/// damaged or cut short; what was expanded before is written already.
procedure ZDecompressStream(InStream, OutStream: TStream);

implementation

{$I System.ZLib/Streams.Implementation.inc}

procedure CopyZLibStream(Source, Dest: TStream);
begin
  var Buffer: TBytes;
  SetLength(Buffer, ZLibChunkSize);
  repeat
    var N := Source.Read(Buffer, Length(Buffer));
    if N = 0 then
      Break;
    Dest.WriteBuffer(Buffer, N);
  until False;
end;

procedure ZCompressStream(InStream, OutStream: TStream; Level: TZCompressionLevel);
begin
  var Sink := TZCompressionStream.Create(Level, OutStream);
  try
    CopyZLibStream(InStream, Sink);
  except
    Sink.FFailed := True;
    raise;
  end;
  Sink.Close;
end;

procedure ZDecompressStream(InStream, OutStream: TStream);
begin
  var Source := TZDecompressionStream.Create(InStream);
  CopyZLibStream(Source, OutStream);
end;

procedure ZCompress(const InBuffer: TBytes; out OutBuffer: TBytes; Level: TZCompressionLevel);
begin
  var Size := Length(InBuffer);
  if Size <= ZLibChunkSize then
  begin
    // The streams would take longer than the compression of a few bytes.
    var Body := TDeflateEncoder.Create(15, Ord(Level)).EncodeBlock(InBuffer, Size, True);
    OutBuffer := ZLibHeader(Level, 15) + Body + ZLibTrailer(UpdateAdler32(1, InBuffer, 0, Size));
    Exit;
  end;
  var Source := TBytesStream.Create(InBuffer);
  var Sink := TMemoryStream.Create;
  ZCompressStream(Source, Sink, Level);
  OutBuffer := Sink.ToBytes;
end;

procedure ZDecompress(const InBuffer: TBytes; out OutBuffer: TBytes);
const
  HeaderSize = 2;
  TrailerSize = 4;
begin
  var Size := Length(InBuffer);
  if Size < HeaderSize then
    raise EZDecompressionError.Create(UnexpectedEndText);
  var Bits: Byte;
  var Failure := CheckZLibHeader(InBuffer[0], InBuffer[1], 15, Bits);
  if Failure <> '' then
    raise EZDecompressionError.Create(Failure);

  var Decoder := TDeflateDecoder.Create(Bits);
  var Offset := HeaderSize;
  var Checksum: Cardinal := 1;
  // Made when there is more than one chunk of output or input.
  var Sink: TMemoryStream := nil;
  var Plain: TBytes := nil;
  repeat
    var Count := Size - Offset;
    if Count > ZLibChunkSize then
      Count := ZLibChunkSize;
    var InputEnd := Offset + Count;
    var Chunk := Decoder.DecodeChunk(InBuffer, Offset, Count, ZLibChunkSize);
    if Chunk.Failure <> '' then
      raise EZDecompressionError.Create(Chunk.Failure);
    Inc(Offset, Chunk.Consumed);
    var N := Length(Chunk.Data);
    Checksum := UpdateAdler32(Checksum, Chunk.Data, 0, N);

    if Chunk.Finished then
    begin
      if Size - Offset < TrailerSize then
        raise EZDecompressionError.Create(UnexpectedEndText);
      if ReadZLibTrailer(InBuffer, Offset) <> Checksum then
        raise EZDecompressionError.Create(ChecksumMismatchText);
      if Sink = nil then
        Plain := Chunk.Data
      else
      begin
        Sink.WriteBuffer(Chunk.Data, N);
        Plain := Sink.ToBytes;
      end;
      Break;
    end;

    if (N < ZLibChunkSize) and (InputEnd = Size) then
      raise EZDecompressionError.Create(UnexpectedEndText);
    if Sink = nil then
      Sink := TMemoryStream.Create;
    Sink.WriteBuffer(Chunk.Data, N);
  until False;
  OutBuffer := Plain;
end;

function ZCompressStr(const S: string; Level: TZCompressionLevel): TBytes;
begin
  ZCompress(TEncoding.UTF8.GetBytes(S), Result, Level);
end;

function ZDecompressStr(const B: TBytes): string;
begin
  var Plain: TBytes;
  ZDecompress(B, Plain);
  Result := TEncoding.UTF8.GetString(Plain);
end;

end.
