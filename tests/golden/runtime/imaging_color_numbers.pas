program ImagingColorNumbers;

// A TRgbaColor from a number $RRGGBBAA (docs/spec/stdlib/Puy.Imaging/README.md 2.1).

uses
  Puy.Imaging;

const
  Ink = $3366CC80;

procedure Show(const Color: TRgbaColor);
begin
  WriteLn(Color.R, ' ', Color.G, ' ', Color.B, ' ', Color.A);
end;

begin
  Show($01020304);
  // Over the largest Integer
  Show($FFFEFDFC);
  Show(Ink);
  Show(0);
  var Value: Cardinal := $89ABCDEF;
  Show(Value);
  var Colors: TArray<TRgbaColor> := [$FF0000FF, Ink];
  for var Color in Colors do
    Show(Color);
  var Image := TPixelImage.Create(1, 1);
  Image.Colors[0, 0] := $0A0B0C0D;
  for var B in Image.Pixels do
    Write(B, ' ');
  WriteLn;
end.
