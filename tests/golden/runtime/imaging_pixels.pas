program ImagingPixels;

// The pixels of TPixelImage (docs/spec/stdlib/Puy.Imaging/README.md 2, 3): their order in the
// array, reading and writing one, an image made over an array, that assigning shares the pixels
// and Clone does not, and the empty image.

uses
  System.SysUtils, Puy.Imaging;

function Text(const Bytes: TBytes): string;
begin
  Result := '';
  for var B in Bytes do
    Result := Result + ' ' + IntToStr(B);
end;

begin
  var A := TPixelImage.Create(2, 3);
  WriteLn(A.Width, 'x', A.Height, ' ', Length(A.Pixels), ':', Text(A.Pixels));

  A.Colors[1, 0] := TRgbaColor.Create(1, 2, 3, 4);
  A.Colors[0, 2] := TRgbaColor.Create(5, 6, 7);
  WriteLn(Text(A.Pixels));
  var C := A.Colors[0, 2];
  WriteLn(C.R, ' ', C.G, ' ', C.B, ' ', C.A);
  WriteLn(A.RowStart(0), ' ', A.RowStart(2));

  // Writing through a variable that holds the array writes the image
  var P := A.Pixels;
  P[A.RowStart(1)] := 9;
  WriteLn('through a variable: ', A.Colors[0, 1].R);

  // Assigning shares, Clone copies
  var B := A;
  var D := A.Clone;
  B.Colors[0, 0] := TRgbaColor.Create(10, 20, 30, 40);
  WriteLn('assigned: ', A.Colors[0, 0].G, ', cloned: ', D.Colors[0, 0].G, ' of ', D.Width, 'x',
    D.Height);

  // FromPixels keeps the array it is given
  var Raw: TBytes := [1, 2, 3, 4, 5, 6, 7, 8];
  var F := TPixelImage.FromPixels(1, 2, Raw);
  Raw[4] := 50;
  WriteLn('kept: ', F.Colors[0, 1].R);
  // A variable given another length has an array of its own from then on
  SetLength(Raw, 1);
  WriteLn('length: ', Length(Raw), ' ', Length(F.Pixels));

  var E := Default(TPixelImage);
  WriteLn('empty: ', E.Width, 'x', E.Height, ' ', Length(E.Pixels), ' ', E.Clone.Width);
end.
