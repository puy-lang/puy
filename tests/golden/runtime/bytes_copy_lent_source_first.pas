program BytesCopyLentSourceFirst;

// When both ranges contain a lent byte, BytesCopy must report the source index first
// (docs/spec/bytecode.md 2.22, I109).

uses
  System.SysUtils, System.Classes;

var
  S: TBytesStream;
  Src, Dst: TBytes;

procedure WhileLent(var X, Y: Byte);
begin
  try
    S.Read(Dst, 0, 2);
  except
    on E: EAliasError do
      WriteLn(E.ClassName, ': ', E.Message);
  end;
end;

begin
  S := TBytesStream.Create([65, 66]);
  Src := S.Bytes;
  SetLength(Dst, 2);
  WhileLent(Src[1], Dst[0]);
end.
