program ZLibAPI;

// Compare the shared API with the same program on both compilers. The golden round-trip
// case checks Puy's automatic stream finalization. This case leaves the memory streams
// alive until program exit on compilers with manual lifetime management.
uses
  System.SysUtils, System.Classes, System.ZLib;

procedure CheckBytes(const Plain, Restored: TBytes);
var
  I: Integer;
  Same: Boolean;
begin
  Same := Length(Plain) = Length(Restored);
  if Same then
    for I := 0 to Length(Plain) - 1 do
      if Plain[I] <> Restored[I] then
        Same := False;
  WriteLn(Same, ' ', Length(Restored));
end;

procedure CheckWrite(Encoder: TZCompressionStream; const Plain: TBytes);
begin
  if Encoder.Write(Plain, 0, Length(Plain)) <> Length(Plain) then
    Halt(1);
end;

procedure CheckRead(Stream: TStream; const Plain: TBytes);
var
  Restored: TBytes;
  Count: Integer;
begin
  SetLength(Restored, Length(Plain));
  Count := Stream.Read(Restored, 0, Length(Restored));
  SetLength(Restored, Count);
  CheckBytes(Plain, Restored);
end;

var
  Plain, Encoded, Restored, Raw: TBytes;
  Source, Compressed, Decoded: TMemoryStream;
  S: string;
begin
  S := 'Object Pascal';
  Plain := TEncoding.UTF8.GetBytes(S);
  ZCompress(Plain, Encoded, TZCompressionLevel.zcFastest);
  ZDecompress(Encoded, Restored);
  CheckBytes(Plain, Restored);
  S := ZDecompressStr(ZCompressStr(S, TZCompressionLevel.zcMax));
  WriteLn(S = 'Object Pascal', ' ', Length(S));

  Source := TMemoryStream.Create;
  Compressed := TMemoryStream.Create;
  Decoded := TMemoryStream.Create;
  Source.Write(Plain, 0, Length(Plain));
  Source.Position := 0;
  ZCompressStream(Source, Compressed, TZCompressionLevel.zcNone);
  Compressed.Position := 0;
  ZDecompressStream(Compressed, Decoded);
  Decoded.Position := 0;
  CheckRead(Decoded, Plain);

  Compressed.Position := 0;
  CheckRead(TZDecompressionStream.Create(Compressed), Plain);
  // The two-byte zlib header and four-byte Adler-32 trailer enclose raw DEFLATE.
  Raw := Copy(Encoded, 2, Length(Encoded) - 6);
  CheckRead(TZDecompressionStream.Create(TBytesStream.Create(Raw), -15), Plain);

  CheckWrite(TZCompressionStream.Create(TMemoryStream.Create), Plain);
  CheckWrite(TZCompressionStream.Create(TMemoryStream.Create,
    TZCompressionLevel.zcDefault, -15), Plain);
end.
