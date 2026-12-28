// puy-test: memory-limit=2m
program ZLibKeptResults;

// The result of ZDecompress holds only its own bytes, not the room it was decompressed into, so
// that a program can keep many small ones: 2,000 of 300 bytes are well within the limit.
uses
  System.SysUtils,
  System.ZLib;

begin
  var Plain: TBytes;
  SetLength(Plain, 300);
  var Coded: TBytes;
  ZCompress(Plain, Coded);
  var Kept: TArray<TBytes>;
  SetLength(Kept, 2000);
  for var I := 0 to High(Kept) do
  begin
    var Back: TBytes;
    ZDecompress(Coded, Back);
    Kept[I] := Back;
  end;
  WriteLn(Length(Kept[1999]));
end.
