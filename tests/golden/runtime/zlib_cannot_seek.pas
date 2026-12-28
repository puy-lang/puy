program ZLibCannotSeek;

// What asks CanSeek before it reads takes a decompression stream as one that cannot seek, and
// does not fail on its Size or on going back (docs/spec/stdlib/System.ZLib/README.md 1).

uses
  System.SysUtils, System.Classes, System.ZLib, Puy.Zstd;

function Compressed(const S: string; Bits: Integer): TBytes;
begin
  var M := TMemoryStream.Create;
  var Z := TZCompressionStream.Create(M, TZCompressionLevel.zcDefault, Bits);
  Z.WriteText(S);
  Z.Close;
  Result := M.ToBytes;
end;

begin
  // One in another, with bytes after the end of the inner data: they are not given back
  var Inner := Compressed('inner', 15) + [1, 2, 3];
  var M := TMemoryStream.Create;
  var Outer := TZCompressionStream.Create(M);
  Outer.WriteBuffer(Inner, Length(Inner));
  Outer.Close;
  M.Position := 0;
  var Text := TStringStream.Create;
  Text.CopyFrom(TZDecompressionStream.Create(TZDecompressionStream.Create(M)));
  WriteLn(Text.DataString);

  // What reads the rest of a stream: another format, a reader
  var S := StringOfChar('x', 99990) + '0123456789';
  M := TMemoryStream.Create;
  ZstdCompressStream(TZDecompressionStream.Create(TBytesStream.Create(Compressed(S, 15))), M);
  WriteLn(ZstdDecompressStr(M.ToBytes) = S);
  var R := TBinaryReader.Create(TZDecompressionStream.Create(TBytesStream.Create(Compressed('ab', 15))));
  WriteLn(R.PeekChar, ' ', R.ReadChar, R.ReadChar);
end.
