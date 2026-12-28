program ZLibCopyFrom;

// A decompression stream does not know its size: CanSeek is False, though Seek still skips
// forward, so CopyFrom without a count copies from the position to the end
// (docs/spec/stdlib/System.ZLib/README.md 1).

uses
  System.SysUtils, System.Classes, System.ZLib;

function Compressed(const S: string; Bits: Integer): TBytes;
begin
  var M := TMemoryStream.Create;
  var Z := TZCompressionStream.Create(M, TZCompressionLevel.zcDefault, Bits);
  Z.WriteText(S);
  Z.Close;
  Result := M.ToBytes;
end;

begin
  var S := StringOfChar('x', 99990) + '0123456789';

  for var Bits in [15, -15, 31] do
  begin
    var Z := TZDecompressionStream.Create(TBytesStream.Create(Compressed(S, Bits)), Bits);
    var Text := TStringStream.Create;
    WriteLn(Bits, ': ', Z.CanSeek, ' ', Text.CopyFrom(Z), ' ', Text.DataString = S, ' ', Z.Position);
  end;

  // Forward Seek and Position stay; the copy starts there
  var Z := TZDecompressionStream.Create(TBytesStream.Create(Compressed(S, 15)));
  WriteLn(Z.Seek(99990, TSeekOrigin.soBeginning), ' ', Z.Position);
  var Text := TStringStream.Create;
  WriteLn(Text.CopyFrom(Z), ' ', Text.DataString);
  try
    Z.Position := 0;
  except
    on E: EStreamError do
      WriteLn(E.ClassName, ': ', E.Message);
  end;

  // Broken data is the error of the decompression, not an end
  var Cut := Copy(Compressed(S, 15), 0, 20);
  Text := TStringStream.Create;
  try
    Text.CopyFrom(TZDecompressionStream.Create(TBytesStream.Create(Cut)));
  except
    on E: EZDecompressionError do
      WriteLn(E.ClassName, ': ', E.Message);
  end;
end.
