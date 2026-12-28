program ImagingJpegWriteOutOfMemory;

// Writing JPEG raises EOutOfMemory when the samples of a row of blocks or the file do not fit in
// what is left to the isolate, and needs much less than the pixels
// (docs/spec/stdlib/Puy.Imaging/JpegWrite.md 2).

uses
  Puy.Imaging,
  Puy.Runtime,
  System.SysUtils;

procedure Check(const Name: string; Room: Int64; const Img: TPixelImage);
begin
  TMemory.SetIsolateLimit(TMemory.IsolateUsed + Room);
  try
    WriteLn(Name, ': ', Length(Img.EncodeJpeg(100)) > 1000);
  except
    on E: EOutOfMemory do
      WriteLn(Name, ': ', E.ClassName, ': ', E.Message);
  end;
  TMemory.SetIsolateLimit(0);
end;

begin
  // 4000000 bytes of pixels; the samples of 16 rows take about 100000 bytes
  var Img := TPixelImage.Create(1000, 1000);
  Check('samples', 90000, Img);
  Check('flat', 200000, Img);

  // Noise, whose file is larger than a megabyte
  var P := Img.Pixels;
  var Noise: Int64 := 1;
  for var I := 0 to High(P) do
  begin
    Noise := Noise * 48271 mod 2147483647;
    P[I] := Noise shr 8 and 255;
  end;
  Check('noise', 1000000, Img);
  Check('noise with room', 8000000, Img);
end.
