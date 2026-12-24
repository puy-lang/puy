program ImagingPngWrite;

// What is written as PNG reads back as the same pixels, at every compression: RGB if every pixel
// is opaque, RGBA otherwise (docs/spec/stdlib/Puy.Imaging/Png.md 2).

uses
  Puy.Imaging,
  System.SysUtils;

function SamePixels(const A, B: TPixelImage): Boolean;
begin
  if (A.Width <> B.Width) or (A.Height <> B.Height) then
    Exit(False);
  var P := A.Pixels;
  var Q := B.Pixels;
  for var I := 0 to High(P) do
    if P[I] <> Q[I] then
      Exit(False);
  Result := True;
end;

procedure Check(const Name: string; const Img: TPixelImage);
begin
  var Smallest := 0;
  for var C := Low(TPngCompression) to High(TPngCompression) do
  begin
    var Data := Img.EncodePng(C);
    Smallest := Length(Data);
    Assert(SamePixels(TPixelImage.Decode(Data), Img), Name);
    // The type of the colors is the 26th byte: 2 is RGB, 6 is RGBA
    if C = TPngCompression.Fast then
    begin
      Assert(Length(Img.EncodePng) = Length(Data), 'the default is Fast');
      Write(Name, ': type ', Data[25], ', depth ', Data[24]);
    end;
  end;
  WriteLn(', compressed: ', Smallest < Length(Img.Pixels) div 2);
end;

// A different kind of picture in each band, so that the rows want different filters
function Picture(Width, Height: Integer): TPixelImage;
begin
  Result := TPixelImage.Create(Width, Height);
  var P := Result.Pixels;
  var Noise: Int64 := 1;
  for var Y := 0 to Height - 1 do
    for var X := 0 to Width - 1 do
    begin
      var I := Result.RowStart(Y) + X * 4;
      Noise := Noise * 48271 mod 2147483647;
      case Y * 4 div Height of
        0: P[I] := X * 3 and 255;
        1: P[I] := Y * 5 and 255;
        2: P[I] := (X + Y) div 2 and 255;
      else
        P[I] := Noise and 15;
      end;
      P[I + 1] := 255 - P[I];
      P[I + 2] := 77;
      P[I + 3] := 255;
    end;
end;

begin
  var Dot := TPixelImage.Create(1, 1);
  Check('transparent dot', Dot);
  Dot.Colors[0, 0] := TRgbaColor.Create(1, 2, 3);
  Check('opaque dot', Dot);

  Check('row', Picture(700, 1));
  Check('column', Picture(1, 700));
  var Img := Picture(300, 200);
  Check('opaque', Img);
  Img.Colors[299, 199] := TRgbaColor.Create(9, 8, 7, 254);
  Check('one pixel not opaque', Img);

  // The colors of transparent pixels are kept
  Img := TPixelImage.Create(2, 1);
  Img.Colors[1, 0] := TRgbaColor.Create(10, 20, 30, 0);
  Img := TPixelImage.Decode(Img.EncodePng);
  WriteLn(
    Img.Colors[1, 0].R,
    ' ',
    Img.Colors[1, 0].G,
    ' ',
    Img.Colors[1, 0].B,
    ' ',
    Img.Colors[1, 0].A
  );

  try
    Default(TPixelImage).EncodePng;
  except
    on E: EInvalidOperation do
      WriteLn(E.Message);
  end;
end.
