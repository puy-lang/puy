program ImagingMoves;

// Crop, the turns by 90 degrees and the mirrors (docs/spec/stdlib/Puy.Imaging/README.md 4) on an
// image of 3 by 2 pixels, which tells a turn from the opposite one. Every pixel keeps its four
// bytes together, and the image they are called on does not change.

uses
  System.SysUtils, Puy.Imaging;

// Each pixel as its R; '!' if its other bytes did not come with it
procedure Show(const Name: string; const Img: TPixelImage);
begin
  WriteLn(Name, ' ', Img.Width, 'x', Img.Height, ' ', Length(Img.Pixels));
  for var Y := 0 to Img.Height - 1 do
  begin
    var Line: string := ' ';
    for var X := 0 to Img.Width - 1 do
    begin
      var C := Img.Colors[X, Y];
      Line := Line + ' ' + IntToStr(C.R);
      if (C.G <> C.R + 10) or (C.B <> C.R + 20) or (C.A <> C.R + 30) then
        Line := Line + '!';
    end;
    WriteLn(Line);
  end;
end;

begin
  var Img := TPixelImage.Create(3, 2);
  for var I := 0 to 5 do
    Img.Colors[I mod 3, I div 3] := TRgbaColor.Create(I + 1, I + 11, I + 21, I + 31);

  Show('image', Img);
  Show('rotate 90', Img.Rotate90);
  Show('rotate 180', Img.Rotate180);
  Show('rotate 270', Img.Rotate270);
  Show('flip horizontal', Img.FlipHorizontal);
  Show('flip vertical', Img.FlipVertical);
  Show('crop 2x1 at (1, 1)', Img.Crop(1, 1, 2, 1));
  Show('crop 1x2 at (0, 0)', Img.Crop(0, 0, 1, 2));
  Show('image', Img);

  // The whole image is a crop too, with pixels of its own
  var Whole := Img.Crop(0, 0, 3, 2);
  Whole.Colors[0, 0] := TRgbaColor.Create(0, 0, 0);
  WriteLn('own pixels: ', Img.Colors[0, 0].R);

  // Four turns, and a turn and the opposite one, give the image back
  Show('four turns', Img.Rotate90.Rotate90.Rotate90.Rotate90);
  Show('there and back', Img.Rotate90.Rotate270);
end.
