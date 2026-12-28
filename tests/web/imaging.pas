program WebImaging;

// Puy.Imaging gives the same bytes in the browser as on the other targets
// (docs/spec/stdlib/Puy.Imaging/README.md): the CRC-32 of what each operation makes. The cases
// of tests/golden/ run natively and on WASI only; the expected output here was written natively.

uses
  Puy.Imaging,
  System.Hash,
  System.SysUtils;

function Crc(const Data: TBytes): string;
begin
  var Hash := THashCRC32.Create;
  Hash.Update(Data);
  Result := Hash.HashAsString;
end;

procedure Show(const Name: string; const Img: TPixelImage);
begin
  WriteLn(Name, ': ', Img.Width, 'x', Img.Height, ' ', Crc(Img.Pixels));
end;

begin
  // Smooth shades with some noise, and all kinds of opacity in the lower half
  var Source := TPixelImage.Create(97, 61);
  var P := Source.Pixels;
  var Seed: Int64 := 1;
  for var I := 0 to High(P) do
  begin
    Seed := Seed * 48271 mod 2147483647;
    if I mod 4 < 3 then
      P[I] := (I div 4 mod 97 * 2 + (Seed shr 8 and 31)) and 255
    else if I < Length(P) div 2 then
      P[I] := 255
    else
      P[I] := Seed shr 8 and 255;
  end;
  Show('source', Source);

  for var C := Low(TPngCompression) to High(TPngCompression) do
  begin
    var Png := Source.EncodePng(C);
    WriteLn('png ', Ord(C), ': ', Length(Png), ' ', Crc(Png));
    Show('read back', TPixelImage.Decode(Png));
  end;

  var Options := Default(TJpegOptions);
  for var Quality in [30, 85, 100] do
    for var Full := False to True do
    begin
      Options.Quality := Quality;
      Options.FullColors := Full;
      var Jpeg := Source.EncodeJpeg(Options);
      WriteLn('jpeg ', Quality, ' ', Full, ': ', Length(Jpeg), ' ', Crc(Jpeg));
      Show('read back', TPixelImage.Decode(Jpeg));
    end;

  for var R := Low(TResampling) to High(TResampling) do
  begin
    Show('smaller ' + IntToStr(Ord(R)), Source.Resize(31, 17, R));
    Show('larger ' + IntToStr(Ord(R)), Source.Resize(150, 111, R));
    Show('to fit ' + IntToStr(Ord(R)), Source.ResizeToFit(40, 40, R));
  end;
  Show('moved', Source.Crop(3, 5, 80, 50).Rotate90.FlipHorizontal);

  try
    TPixelImage.Decode(Copy(Source.EncodePng, 0, 500));
  except
    on E: EImageError do
      WriteLn(E.ClassName, ': ', E.Message);
  end;
end.
