unit System.ZLib;

interface

uses
  System.Classes,
  System.SysUtils,
  System.ZLib.Native;

type
  TZCompressionLevel = (zcNone, zcFastest, zcDefault, zcMax);
  EZLibError = class(Exception);
  EZCompressionError = class(EZLibError);
  EZDecompressionError = class(EZLibError);

{$I System.ZLib/Streams.Interface.inc}

procedure ZCompress(
  const InBuffer: TBytes;
  out OutBuffer: TBytes;
  Level: TZCompressionLevel = TZCompressionLevel.zcDefault
);
procedure ZDecompress(const InBuffer: TBytes; out OutBuffer: TBytes);
function ZCompressStr(
  const S: string;
  Level: TZCompressionLevel = TZCompressionLevel.zcDefault
): TBytes;
function ZDecompressStr(const B: TBytes): string;
procedure ZCompressStream(
  InStream, OutStream: TStream;
  Level: TZCompressionLevel = TZCompressionLevel.zcDefault
);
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
  var Source := TBytesStream.Create(InBuffer);
  var Sink := TMemoryStream.Create;
  ZCompressStream(Source, Sink, Level);
  OutBuffer := Sink.ToBytes;
end;

procedure ZDecompress(const InBuffer: TBytes; out OutBuffer: TBytes);
begin
  var Source := TBytesStream.Create(InBuffer);
  var Sink := TMemoryStream.Create;
  ZDecompressStream(Source, Sink);
  OutBuffer := Sink.ToBytes;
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
