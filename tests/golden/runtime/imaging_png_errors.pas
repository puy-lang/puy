program ImagingPngErrors;

// Broken PNGs and the limits of reading (docs/spec/stdlib/Puy.Imaging/Png.md 1.1, README.md 5.1).
// Every checksum is right unless the case is about it, so that the other checks are reached.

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

function PackedRows(const Rows: TBytes): TBytes;
begin
  var Data: TBytes;
  ZCompress(Rows, Data);
  Result := Chunk('IDAT', Data);
end;

procedure Check(const Name: string; const Data: TBytes; const Limits: TImageLimits); overload;
begin
  var Options := Default(TImageReadOptions);
  Options.Limits := Limits;
  try
    var Img := TPixelImage.Decode(Data, Options);
    WriteLn(Name, ': ', Img.Width, ' x ', Img.Height);
  except
    on E: Exception do
      WriteLn(Name, ': ', E.ClassName, ': ', E.Message);
  end;
end;

procedure Check(const Name: string; const Data: TBytes); overload;
begin
  Check(Name, Data, Default(TImageLimits));
end;

function MakeLimits(MaxSide: Integer; MaxPixels: Int64): TImageLimits;
begin
  Result := Default(TImageLimits);
  Result.MaxSide := MaxSide;
  Result.MaxPixels := MaxPixels;
end;

begin
  // 2 x 2 pixels of gray
  var Head := Header(2, 2, 8, 0);
  var Rows: TBytes := [0, 1, 2, 0, 3, 4];
  var Body := PackedRows(Rows);
  var Tail := Chunk('IEND', nil);
  var Good := Png([Head, Body, Tail]);
  Check('good', Good);
  Check('after the end', Join(Good, [1, 2, 3]));
  Check(
    'no window',
    Png([Head, Chunk('IDAT', Join([$08, $1D], Copy(Body, 10, Length(Body) - 14))), Tail])
  );

  // The data may be split anywhere, into parts that may be empty
  var Parts: TBytes := Chunk('IDAT', nil);
  var Whole := Copy(Body, 8, Length(Body) - 12);
  for var B in Whole do
    Parts := Join(Join(Parts, Chunk('IDAT', [B])), Chunk('IDAT', nil));
  var Split := TPixelImage.Decode(Png([Head, Parts, Tail]));
  WriteLn(
    'split: ',
    Split.Colors[0, 0].R,
    Split.Colors[1, 0].R,
    Split.Colors[0, 1].R,
    Split.Colors[1, 1].R
  );

  WriteLn('-- the file');
  Check('empty', nil);
  Check('text', TEncoding.ASCII.GetBytes('not an image'));
  Check('signature only', Copy(Good, 0, 8));
  Check('no end', Copy(Good, 0, Length(Good) - 12));
  Check('end cut', Copy(Good, 0, Length(Good) - 1));
  var Bad := Copy(Good);
  Bad[16 + 3] := 3;
  Check('header changed', Bad);
  // More than what the size of the file already rules out
  var Large := TPixelImage.Create(300, 300).EncodePng;
  Check('large cut', Copy(Large, 0, Length(Large) - 40));
  Bad := Copy(Good);
  Bad[Length(Bad) - 1] := 0;
  Check('end changed', Bad);
  Check('length too large', Join(Png([Head]), BigEndian(4294967295)));

  WriteLn('-- the header');
  Check('width 0', Png([Header(0, 2, 8, 0), Body, Tail]));
  Check('height too large', Png([Header(2, 2147483648, 8, 0), Body, Tail]));
  Check('type 1', Png([Header(2, 2, 8, 1), Body, Tail]));
  Check('depth 3', Png([Header(2, 2, 3, 0), Body, Tail]));
  Check('rgb of 4 bits', Png([Header(2, 2, 4, 2), Body, Tail]));
  Check('header too short', Png([Chunk('IHDR', [0, 0, 0, 1]), Body, Tail]));

  WriteLn('-- the chunks');
  Check('no header', Png([Body, Tail]));
  Check('two headers', Png([Head, Head, Body, Tail]));
  Check('no data', Png([Head, Tail]));
  Check('data in two places', Png([Head, Body, Chunk('teXt', nil), Body, Tail]));
  Check('unknown and optional', Png([Head, Chunk('puYz', [1]), Body, Tail]));
  Check('unknown and critical', Png([Head, Chunk('PUYZ', [1]), Body, Tail]));

  WriteLn('-- the palette');
  var Indexed := Header(2, 2, 8, 3);
  var Palette := Chunk('PLTE', [9, 9, 9, 8, 8, 8, 7, 7, 7, 6, 6, 6, 5, 5, 5]);
  Check('good', Png([Indexed, Palette, Body, Tail]));
  Check('no palette', Png([Indexed, Body, Tail]));
  Check('palette after the data', Png([Indexed, Body, Palette, Tail]));
  Check('two palettes', Png([Indexed, Palette, Palette, Body, Tail]));
  Check('not a multiple of 3', Png([Indexed, Chunk('PLTE', [1, 2, 3, 4]), Body, Tail]));
  Check('too many colors', Png([Header(2, 2, 1, 3), Palette, Body, Tail]));
  Check('too few colors', Png([Indexed, Chunk('PLTE', [1, 2, 3, 4, 5, 6]), Body, Tail]));
  Check('opacities first', Png([Indexed, Chunk('tRNS', [1]), Palette, Body, Tail]));
  Check(
    'too many opacities',
    Png([Indexed, Palette, Chunk('tRNS', [1, 2, 3, 4, 5, 6]), Body, Tail])
  );
  Check('transparent gray of 1 byte', Png([Head, Chunk('tRNS', [1]), Body, Tail]));

  WriteLn('-- the data');
  Check('one row', Png([Head, PackedRows([0, 1, 2]), Tail]));
  Check('three rows', Png([Head, PackedRows([0, 1, 2, 0, 3, 4, 0, 5, 6]), Tail]));
  Check('filter 5', Png([Head, PackedRows([0, 1, 2, 5, 3, 4]), Tail]));
  Check('not zlib', Png([Head, Chunk('IDAT', [1, 2, 3, 4, 5]), Tail]));
  Check('a byte of data', Png([Head, Chunk('IDAT', [$78]), Tail]));
  var Data := Copy(Body, 8, Length(Body) - 12);
  Check('data cut', Png([Head, Chunk('IDAT', Copy(Data, 0, 6)), Tail]));
  Check('no checksum', Png([Head, Chunk('IDAT', Copy(Data, 0, Length(Data) - 4)), Tail]));
  Data[High(Data)] := Data[High(Data)] xor 1;
  Check('checksum changed', Png([Head, Chunk('IDAT', Data), Tail]));
  // A block of the type 3, which DEFLATE does not have
  Check('damaged block', Png([Head, Chunk('IDAT', [$78, $9C, 7, 0, 0, 0, 0]), Tail]));

  WriteLn('-- the limits');
  Check('default side', Png([Header(32769, 1, 8, 0), Body, Tail]));
  Check('largest side', Png([Header(32768, 1, 8, 0), PackedRows(Rows), Tail]));
  Check('default pixels', Png([Header(10000, 5001, 8, 0), Body, Tail]));
  // Refused for its length, before room for 200 MB is made
  Check('too short for its size', Png([Header(10000, 5000, 8, 0), Body, Tail]));
  Check('side 1', Good, MakeLimits(1, 0));
  Check('side 2', Good, MakeLimits(2, 0));
  Check('3 pixels', Good, MakeLimits(0, 3));
  Check('4 pixels', Good, MakeLimits(0, 4));
  Check(
    'over one array',
    Png([Header(MaxInt, MaxInt, 8, 0), Body, Tail]),
    MakeLimits(MaxInt, High(Int64))
  );
  Check('negative side', Good, MakeLimits(-1, 0));
  Check('negative pixels', nil, MakeLimits(0, -1));

  // The header alone is enough for ReadInfo, and the limits do not matter
  var Info := TPixelImage.ReadInfo(Png([Header(100000, 90000, 16, 6)]));
  WriteLn(Info.Format, ' ', Info.Width, ' x ', Info.Height, ', orientation ', Info.Orientation);
  try
    TPixelImage.ReadInfo([1, 2, 3]);
  except
    on E: EImageError do
      WriteLn(E.Message);
  end;
end.
