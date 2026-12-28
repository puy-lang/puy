program ImagingOutOfMemory;

// An image that does not fit in the limit of the isolate raises EOutOfMemory, which can be
// caught, in Pascal and in the Rust part alike (docs/spec/stdlib/Puy.Imaging/README.md 5), and
// the image it was made from can still be used.

uses
  System.SysUtils, Puy.Imaging, Puy.Runtime;

procedure Check(const Name: string; const Body: TProc);
begin
  try
    Body();
    WriteLn(Name, ': no error');
  except
    on E: EOutOfMemory do
      WriteLn(Name, ': ', E.ClassName, ': ', E.Message);
  end;
end;

begin
  // 1000000 bytes of pixels, and room for half as many again
  var Img := TPixelImage.Create(500, 500);
  Img.Colors[499, 0] := TRgbaColor.Create(7, 8, 9);
  TMemory.SetIsolateLimit(TMemory.IsolateUsed + 500000);

  Check('create', procedure begin TPixelImage.Create(500, 500); end);
  Check('clone', procedure begin Img.Clone; end);
  Check('crop', procedure begin Img.Crop(0, 0, 500, 400); end);
  Check('rotate', procedure begin Img.Rotate90; end);
  Check('flip', procedure begin Img.FlipVertical; end);
  Check('resize', procedure begin Img.Resize(500, 400); end);
  Check('small resize', procedure begin Img.Resize(200, 200); end);
  Check('small crop', procedure begin Img.Crop(0, 0, 500, 100); end);

  TMemory.SetIsolateLimit(0);
  WriteLn(Img.Rotate90.Colors[499, 499].G);
end.
