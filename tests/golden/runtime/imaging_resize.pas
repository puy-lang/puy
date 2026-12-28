program ImagingResize;

// Resizing with each TResampling (docs/spec/stdlib/Puy.Imaging/Resize.md 1 and 2): the new
// pixels, the colors next to transparent pixels, the same size, and the same result on every
// target.

uses
  Puy.Imaging,
  System.SysUtils;

const
  Names: array[TResampling] of string = ('Nearest', 'Linear', 'Lanczos3');

function Gray(Width, Height: Integer; const Values: TArray<Integer>): TPixelImage;
begin
  Result := TPixelImage.Create(Width, Height);
  for var I := 0 to High(Values) do
    Result.Colors[I mod Width, I div Width] :=
        TRgbaColor.Create(Values[I], Values[I], Values[I]);
end;

// The R of each pixel; '!' if the pixel is not an opaque gray
procedure ShowGray(const Name: string; const Img: TPixelImage);
begin
  WriteLn(Name, ' ', Img.Width, 'x', Img.Height);
  for var Y := 0 to Img.Height - 1 do
  begin
    var Line: string := ' ';
    for var X := 0 to Img.Width - 1 do
    begin
      var C := Img.Colors[X, Y];
      Line := Line + ' ' + IntToStr(C.R);
      if (C.G <> C.R) or (C.B <> C.R) or (C.A <> 255) then
        Line := Line + '!';
    end;
    WriteLn(Line);
  end;
end;

procedure ShowPixels(const Name: string; const Img: TPixelImage);
begin
  Write(Name, ':');
  for var X := 0 to Img.Width - 1 do
  begin
    var C := Img.Colors[X, 0];
    Write(' (', C.R, ' ', C.G, ' ', C.B, ' ', C.A, ')');
  end;
  WriteLn;
end;

function Same(const A, B: TPixelImage): Boolean;
begin
  if (A.Width <> B.Width) or (A.Height <> B.Height) then
    Exit(False);
  for var I := 0 to High(A.Pixels) do
    if A.Pixels[I] <> B.Pixels[I] then
      Exit(False);
  Result := True;
end;

function Sum(const Img: TPixelImage): Int64;
begin
  Result := 0;
  for var B in Img.Pixels do
    Result := (Result * 31 + B) mod 1000000007;
end;

begin
  var Edge := Gray(2, 2, [0, 100, 200, 100]);
  var Steps := Gray(6, 1, [0, 0, 0, 240, 240, 240]);
  for var R := Low(TResampling) to High(TResampling) do
  begin
    ShowGray(Names[R] + ' larger', Edge.Resize(4, 4, R));
    ShowGray(Names[R] + ' wider', Steps.Resize(12, 1, R));
    ShowGray(Names[R] + ' narrower', Steps.Resize(4, 1, R));
    ShowGray(Names[R] + ' to one pixel', Edge.Resize(1, 1, R));
    ShowGray(Names[R] + ' wide to tall', Steps.Resize(1, 2, R));
  end;
  WriteLn('default is Linear: ', Same(Steps.Resize(4, 1), Steps.Resize(4, 1, TResampling.Linear)));

  // The red of the transparent pixel does not show, and a faint pixel keeps its color
  var Clear := TPixelImage.Create(2, 1);
  Clear.Colors[0, 0] := TRgbaColor.Create(255, 0, 0, 0);
  Clear.Colors[1, 0] := TRgbaColor.Create(0, 0, 255);
  var Faint := TPixelImage.Create(2, 1);
  Faint.Colors[0, 0] := TRgbaColor.Create(200, 90, 10, 3);
  Faint.Colors[1, 0] := TRgbaColor.Create(200, 90, 10, 1);
  for var R := Low(TResampling) to High(TResampling) do
  begin
    ShowPixels(Names[R] + ' beside transparent', Clear.Resize(4, 1, R));
    ShowPixels(Names[R] + ' of transparent', Clear.Resize(1, 1, R));
    ShowPixels(Names[R] + ' of faint', Faint.Resize(4, 1, R));
  end;

  // Lanczos goes beyond the largest alpha beside an edge, which must not change the color
  var Shape := TPixelImage.Create(6, 1);
  for var X := 3 to 5 do
    Shape.Colors[X, 0] := TRgbaColor.Create(200, 100, 50);
  for var R := Low(TResampling) to High(TResampling) do
    ShowPixels(Names[R] + ' of a shape', Shape.Resize(12, 1, R));

  // The same size gives the same pixels, also the colors that do not show, in an array of its own
  for var R := Low(TResampling) to High(TResampling) do
  begin
    var Copied := Clear.Resize(2, 1, R);
    Write(Names[R], ' same size: ', Same(Clear, Copied));
    Copied.Colors[0, 0] := TRgbaColor.Create(1, 2, 3);
    WriteLn(', own pixels: ', Clear.Colors[0, 0].R = 255);
  end;

  // Noise with all kinds of alpha: the sums are the same on every target
  var Noise := TPixelImage.Create(61, 47);
  var P := Noise.Pixels;
  var Seed: Int64 := 1;
  for var I := 0 to High(P) do
  begin
    Seed := Seed * 48271 mod 2147483647;
    P[I] := Seed shr 8 and 255;
  end;
  var Before := Sum(Noise);
  for var R := Low(TResampling) to High(TResampling) do
    WriteLn(
      Names[R],
      ' noise: ',
      Sum(Noise.Resize(17, 13, R)),
      ' ',
      Sum(Noise.Resize(150, 111, R)),
      ' ',
      Sum(Noise.Resize(150, 5, R)),
      ' ',
      Sum(Noise.Resize(7, 111, R))
    );
  WriteLn('source unchanged: ', Sum(Noise) = Before);
end.
