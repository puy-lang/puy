program ImagingJpegWrite;

// What is written as JPEG reads back as nearly the same pixels, with the colors at half the size
// or at the full one, and is the same file on every target
// (docs/spec/stdlib/Puy.Imaging/JpegWrite.md).

uses
  Puy.Imaging,
  System.Classes,
  System.Hash,
  System.SysUtils;

// Smooth colors, and a sharp edge of the brightness
function Picture(Width, Height: Integer): TPixelImage;
begin
  Result := TPixelImage.Create(Width, Height);
  var P := Result.Pixels;
  for var Y := 0 to Height - 1 do
    for var X := 0 to Width - 1 do
    begin
      var I := Result.RowStart(Y) + X * 4;
      P[I] := X * 160 div Width;
      P[I + 1] := Y * 160 div Height;
      P[I + 2] := 60;
      if X + Y > (Width + Height) div 2 then
        for var J := 0 to 2 do
          Inc(P[I + J], 80);
      P[I + 3] := 255;
    end;
end;

function LargestDifference(const A, B: TPixelImage): Integer;
begin
  Result := 0;
  var P := A.Pixels;
  var Q := B.Pixels;
  Assert(Length(P) = Length(Q));
  for var I := 0 to High(P) do
    if Abs(P[I] - Q[I]) > Result then
      Result := Abs(P[I] - Q[I]);
end;

function Options(Quality: Integer; FullColors: Boolean): TJpegOptions;
begin
  Result := Default(TJpegOptions);
  Result.Quality := Quality;
  Result.FullColors := FullColors;
end;

// The factors of the first component, in the frame header
function Factors(const Data: TBytes): string;
begin
  var I := 2;
  while Data[I + 1] <> $C0 do
    Inc(I, 2 + Data[I + 2] * 256 + Data[I + 3]);
  Result := IntToHex(Data[I + 11], 2);
end;

function HashOf(const Data: TBytes): string;
begin
  var Hash := THashSHA2.Create;
  Hash.Update(Data);
  Result := Hash.HashAsString;
end;

procedure Show(const Name: string; const Color: TRgbaColor);
begin
  WriteLn(Name, ': ', Color.R, ' ', Color.G, ' ', Color.B, ' ', Color.A);
end;

procedure Check(const Name: string; const Body: TProc);
begin
  try
    Body();
    WriteLn(Name, ': no error');
  except
    on E: Exception do
      WriteLn(Name, ': ', E.ClassName, ': ', E.Message);
  end;
end;

begin
  // Blocks that are full, cut and only one pixel
  for var Side in [1, 8, 16, 17, 100] do
  begin
    var Img := Picture(Side, Side div 2 + 1);
    for var Full := False to True do
    begin
      var Data := Img.EncodeJpeg(Options(100, Full));
      Write(Side, ', factors ', Factors(Data), ', off by ');
      WriteLn(LargestDifference(Img, TPixelImage.Decode(Data)));
    end;
  end;

  // The defaults
  var Img := Picture(200, 130);
  var Data := Img.EncodeJpeg;
  WriteLn(HashOf(Data));
  WriteLn(HashOf(Img.EncodeJpeg(Options(40, True))));
  var Same := HashOf(Img.EncodeJpeg(Default(TJpegOptions)));
  WriteLn(Same = HashOf(Data));
  Same := HashOf(Img.EncodeJpeg(0));
  WriteLn(Same = HashOf(Data));
  var S := TMemoryStream.Create;
  Img.SaveToStream(S, TImageFormat.Jpeg);
  WriteLn(S.Size = Length(Data));
  WriteLn(Length(Img.EncodeJpeg(1)) < Length(Img.EncodeJpeg(50)));
  WriteLn(Length(Img.EncodeJpeg(50)) < Length(Data));

  // Transparent pixels lie on the background
  Img := TPixelImage.Create(16, 16);
  Show('on white', TPixelImage.Decode(Img.EncodeJpeg).Colors[5, 5]);
  var Red := Options(100, True);
  Red.Background := TRgbaColor.Create(200, 0, 0, 0);
  Show('on red', TPixelImage.Decode(Img.EncodeJpeg(Red)).Colors[5, 5]);
  for var Y := 0 to 15 do
    for var X := 0 to 15 do
      Img.Colors[X, Y] := TRgbaColor.Create(0, 100, 0, 128);
  Show('half on red', TPixelImage.Decode(Img.EncodeJpeg(Red)).Colors[5, 5]);
  Show('the image itself', Img.Colors[5, 5]);

  Check(
    'quality -1',
    procedure
    begin
      Img.EncodeJpeg(-1);
    end
  );
  Check(
    'quality 101',
    procedure
    begin
      Img.EncodeJpeg(Options(101, False));
    end
  );
  Check(
    'empty',
    procedure
    begin
      Default(TPixelImage).EncodeJpeg;
    end
  );
  // The largest sides; the last blocks reach beyond them
  var ReadOptions := Default(TImageReadOptions);
  ReadOptions.Limits.MaxSide := 65535;
  Img := TPixelImage.Decode(TPixelImage.Create(65535, 1).EncodeJpeg, ReadOptions);
  WriteLn(Img.Width, ' x ', Img.Height);
  Img := TPixelImage.Decode(TPixelImage.Create(1, 65535).EncodeJpeg, ReadOptions);
  WriteLn(Img.Width, ' x ', Img.Height);
  Check(
    'too wide',
    procedure
    begin
      TPixelImage.Create(65536, 1).EncodeJpeg;
    end
  );
  Check(
    'too high',
    procedure
    begin
      TPixelImage.Create(1, 65536).EncodeJpeg;
    end
  );

  // The start of a JPEG without a marker after it is not told as one
  Check(
    'cut',
    procedure
    begin
      TPixelImage.Decode([$FF, $D8]);
    end
  );
end.
