// puy-test: memory-limit=1m
program ZLibMemoryLimit;

// Data of a few kilobytes that decompresses to more than the isolate may use raises EOutOfMemory
// instead of taking the memory outside of the count.
uses
  System.Classes,
  System.SysUtils,
  System.ZLib;

function Bomb: TBytes;
begin
  var Sink := TMemoryStream.Create;
  var Encoder := TZCompressionStream.Create(Sink);
  var Zeros: TBytes;
  SetLength(Zeros, 10000);
  for var I := 1 to 400 do
    Encoder.WriteBuffer(Zeros, Length(Zeros));
  Encoder.Close;
  Result := Sink.ToBytes;
end;

begin
  var Data := Bomb;
  WriteLn(Length(Data) < 32768);
  var Plain: TBytes;
  try
    ZDecompress(Data, Plain);
    WriteLn('unexpected success: ', Length(Plain));
  except
    on E: EOutOfMemory do
      WriteLn(E.ClassName);
  end;
end.
