program ImagingOrientation;

// The Exif orientation of a PNG (docs/spec/stdlib/Puy.Imaging/Files.md 2): applied when reading
// unless KeepOrientation is set, and ignored if the Exif data is broken.

uses
  Puy.Imaging,
  System.SysUtils,
  System.ZLib;

function Join(const A, B: TBytes): TBytes;
begin
  Result := Copy(A);
  SetLength(Result, Length(A) + Length(B));
  for var I := 0 to High(B) do
    Result[Length(A) + I] := B[I];
end;

function BigEndian(Value: Int64): TBytes;
begin
  Result := [Value shr 24 and 255, Value shr 16 and 255, Value shr 8 and 255, Value and 255];
end;

// The CRC-32 of the PNG specification
function Crc32(const Data: TBytes): Int64;
begin
  Result := $FFFFFFFF;
  for var B in Data do
  begin
    Result := Result xor B;
    for var Bit := 1 to 8 do
      if Odd(Result) then
        Result := Result shr 1 xor $EDB88320
      else
        Result := Result shr 1;
  end;
  Result := Result xor $FFFFFFFF;
end;

function Chunk(const Kind: string; const Data: TBytes): TBytes;
begin
  var Body := Join(TEncoding.ASCII.GetBytes(Kind), Data);
  Result := Join(Join(BigEndian(Length(Data)), Body), BigEndian(Crc32(Body)));
end;

function Png(const Chunks: TArray<TBytes>): TBytes;
begin
  Result := [$89, $50, $4E, $47, $0D, $0A, $1A, $0A];
  for var C in Chunks do
    Result := Join(Result, C);
end;

function Header(Width, Height: Int64; Depth, Color: Byte): TBytes;
begin
  Result := Chunk('IHDR', Join(Join(BigEndian(Width), BigEndian(Height)), [Depth, Color, 0, 0, 0]));
end;

// 3 x 2 pixels of gray: 1 2 3 above 4 5 6
function WithExif(const Exif: TBytes): TBytes;
begin
  var Data: TBytes;
  ZCompress([0, 1, 2, 3, 0, 4, 5, 6], Data);
  Result := Png([Header(3, 2, 8, 0), Chunk('eXIf', Exif), Chunk('IDAT', Data), Chunk('IEND', nil)]);
end;

procedure Show(const Name: string; const Data: TBytes; Keep: Boolean = False);
begin
  var Info := TPixelImage.ReadInfo(Data);
  Write(Name, ': ', Info.Width, ' x ', Info.Height, ', orientation ', Info.Orientation, ':');
  var Options := Default(TImageReadOptions);
  Options.KeepOrientation := Keep;
  var Img := TPixelImage.Decode(Data, Options);
  for var Y := 0 to Img.Height - 1 do
  begin
    Write(' ');
    for var X := 0 to Img.Width - 1 do
      Write(Img.Colors[X, Y].R);
  end;
  WriteLn;
end;

begin
  // The TIFF header, one entry (tag $0112, type SHORT, one value) and no other directory
  var Big: TBytes := [
    $4D,
    $4D,
    0,
    42,
    0,
    0,
    0,
    8,
    0,
    1,
    1,
    $12,
    0,
    3,
    0,
    0,
    0,
    1,
    0,
    1,
    0,
    0,
    0,
    0,
    0,
    0
  ];
  for var I := 0 to 9 do
  begin
    Big[19] := I;
    Show('big ' + IntToStr(I), WithExif(Big));
  end;
  Big[19] := 6;
  Show('kept', WithExif(Big), True);

  // Another entry first, and the directory after a gap
  var Little: TBytes := [
    $49,
    $49,
    42,
    0,
    10,
    0,
    0,
    0,
    99,
    99,
    2,
    0,
    $0F,
    $01,
    2,
    0,
    1,
    0,
    0,
    0,
    0,
    0,
    0,
    0,
    $12,
    $01,
    3,
    0,
    1,
    0,
    0,
    0,
    8,
    0,
    0,
    0
  ];
  Show('little', WithExif(Little));

  Show('empty', WithExif(nil));
  Show('no TIFF', WithExif([1, 2, 3, 4, 5, 6, 7, 8]));
  Show('cut', WithExif(Copy(Little, 0, 30)));
  var Bad := Copy(Big);
  Bad[13] := 4;
  Show('wrong type', WithExif(Bad));
  Bad := Copy(Big);
  Bad[17] := 2;
  Show('two values', WithExif(Bad));
  Bad := Copy(Big);
  Bad[4] := 255;
  Show('directory outside', WithExif(Bad));
end.
