program ZLibWrites;

// The encoder keeps the input until a block is complete. The destination must not get a write
// without bytes in the meantime: a stream may take one for the end of the data.
uses
  System.Classes, System.SysUtils, System.ZLib;

type
  TCheckedStream = class(TMemoryStream)
  public
    function Write(const Buffer: TBytes; Offset, Count: Integer): Integer; overload; override;
  end;

function TCheckedStream.Write(const Buffer: TBytes; Offset, Count: Integer): Integer;
begin
  if Count = 0 then
    WriteLn('a write without bytes');
  Result := inherited Write(Buffer, Offset, Count);
end;

function Compress(const Data: TBytes; Level: TZCompressionLevel): TBytes;
begin
  var Dest := TCheckedStream.Create;
  var Encoder := TZCompressionStream.Create(Dest, Level);
  Encoder.WriteBuffer(Data, Length(Data));
  Encoder.Close;
  Result := Dest.ToBytes;
end;

begin
  var Data: TBytes;
  SetLength(Data, 200000);
  for var I := 0 to High(Data) do
    Data[I] := Ord('a') + (I * 7 div 5 + I div 90) mod 23;
  for var Level := TZCompressionLevel.zcNone to TZCompressionLevel.zcMax do
  begin
    var Coded := Compress(Data, Level);
    var Back: TBytes;
    ZDecompress(Coded, Back);
    WriteLn(Ord(Level), ' restored: ', TEncoding.UTF8.GetString(Back) = TEncoding.UTF8.GetString(Data),
      ', smaller: ', Length(Coded) < Length(Data) div 4);
  end;
end.
