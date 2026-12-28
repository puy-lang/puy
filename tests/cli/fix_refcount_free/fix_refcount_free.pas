uses System.SysUtils, System.Classes;

var Buf: TBytes;
SetLength(Buf, 4);
var F := TFileStream.Create('a.bin', fmOpenRead);
try
  F.Read(Buf, 0, Length(Buf));
finally
  F.Free;
end;
