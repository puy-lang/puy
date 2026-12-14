unit Puy.Zstd;

// Zstandard (RFC 8878) compression of bytes, strings and streams, with or without a dictionary.
// The format is in Rust (Puy.Zstd.Native, on the crate shiguredo_zstd); the checks of the
// arguments and the streams are here. See docs/spec/stdlib/Puy.Zstd/README.md.

interface

uses
  Puy.Zstd.Native,
  System.Classes,
  System.SysUtils;

const
  // The default limit of the decompressed size, in bytes (256 MiB)
  ZstdDefaultMaxOutputSize = 256 * 1024 * 1024;

type
  EZstdError = Puy.Zstd.Native.EZstdError;
  EZstdCompressionError = Puy.Zstd.Native.EZstdCompressionError;
  EZstdDecompressionError = Puy.Zstd.Native.EZstdDecompressionError;
  // A dictionary read once and shared by many calls (formatted, or raw content)
  TZstdDictionary = Puy.Zstd.Native.TZstdDictionary;

procedure ZstdCompress(
  const InBuffer: TBytes;
  out OutBuffer: TBytes;
  Dictionary: TZstdDictionary = nil
);
procedure ZstdDecompress(
  const InBuffer: TBytes;
  out OutBuffer: TBytes;
  MaxOutputSize: Int64 = ZstdDefaultMaxOutputSize;
  Dictionary: TZstdDictionary = nil
);
function ZstdCompressStr(const S: string; Dictionary: TZstdDictionary = nil): TBytes;
function ZstdDecompressStr(
  const B: TBytes;
  MaxOutputSize: Int64 = ZstdDefaultMaxOutputSize;
  Dictionary: TZstdDictionary = nil
): string;
procedure ZstdCompressStream(InStream, OutStream: TStream; Dictionary: TZstdDictionary = nil);
procedure ZstdDecompressStream(
  InStream, OutStream: TStream;
  MaxOutputSize: Int64 = ZstdDefaultMaxOutputSize;
  Dictionary: TZstdDictionary = nil
);

implementation

const
  // The size of a read from an input stream
  ZstdReadChunkSize = 64 * 1024;

procedure CheckMaxOutputSize(MaxOutputSize: Int64);
begin
  if MaxOutputSize < 0 then
    raise EArgumentOutOfRangeException.Create('MaxOutputSize must not be negative');
end;

// The bytes of Stream from its position to its end. A stream that can seek is read at once
// into an array of its remaining size; any other is gathered in chunks and copied once more.
function ReadRest(Stream: TStream): TBytes;
begin
  if Stream.CanSeek then
  begin
    var Remaining := Stream.Size - Stream.Position;
    if (Remaining >= 0) and (Remaining <= High(Integer)) then
    begin
      SetLength(Result, Remaining);
      if Remaining > 0 then
        Stream.ReadBuffer(Result, Remaining);
      Exit;
    end;
  end;
  var Sink := TMemoryStream.Create;
  var Buffer: TBytes;
  SetLength(Buffer, ZstdReadChunkSize);
  repeat
    var N := Stream.Read(Buffer, Length(Buffer));
    if N = 0 then
      Break;
    Sink.WriteBuffer(Buffer, N);
  until False;
  Result := Sink.ToBytes;
end;

procedure ZstdCompress(const InBuffer: TBytes; out OutBuffer: TBytes; Dictionary: TZstdDictionary);
begin
  OutBuffer := Puy.Zstd.Native.Compress(InBuffer, Dictionary);
end;

procedure ZstdDecompress(
  const InBuffer: TBytes;
  out OutBuffer: TBytes;
  MaxOutputSize: Int64;
  Dictionary: TZstdDictionary
);
begin
  CheckMaxOutputSize(MaxOutputSize);
  OutBuffer := Puy.Zstd.Native.Decompress(InBuffer, MaxOutputSize, Dictionary);
end;

function ZstdCompressStr(const S: string; Dictionary: TZstdDictionary): TBytes;
begin
  ZstdCompress(TEncoding.UTF8.GetBytes(S), Result, Dictionary);
end;

function ZstdDecompressStr(
  const B: TBytes;
  MaxOutputSize: Int64;
  Dictionary: TZstdDictionary
): string;
begin
  var Plain: TBytes;
  ZstdDecompress(B, Plain, MaxOutputSize, Dictionary);
  Result := TEncoding.UTF8.GetString(Plain);
end;

procedure ZstdCompressStream(InStream, OutStream: TStream; Dictionary: TZstdDictionary);
begin
  var Frame: TBytes;
  ZstdCompress(ReadRest(InStream), Frame, Dictionary);
  OutStream.WriteBuffer(Frame, Length(Frame));
end;

procedure ZstdDecompressStream(
  InStream, OutStream: TStream;
  MaxOutputSize: Int64;
  Dictionary: TZstdDictionary
);
begin
  CheckMaxOutputSize(MaxOutputSize);
  var Plain: TBytes;
  ZstdDecompress(ReadRest(InStream), Plain, MaxOutputSize, Dictionary);
  OutStream.WriteBuffer(Plain, Length(Plain));
end;

end.
