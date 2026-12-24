program ImagingErrors;

// The errors of the arguments and of the size (docs/spec/stdlib/Puy.Imaging/README.md 3 to 5).

uses
  System.SysUtils, Puy.Imaging;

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
  Check('width 0', procedure begin TPixelImage.Create(0, 1); end);
  Check('height -1', procedure begin TPixelImage.Create(1, -1); end);
  // 536870911 pixels are the most that fit; the sizes below are over it
  Check('one row too long', procedure begin TPixelImage.Create(536870912, 1); end);
  Check('largest sides', procedure begin TPixelImage.Create(MaxInt, MaxInt); end);
  Check('pixels of size 0', procedure begin TPixelImage.FromPixels(0, 0, nil); end);
  Check('no pixels', procedure begin TPixelImage.FromPixels(1, 1, nil); end);
  Check('one byte more', procedure begin TPixelImage.FromPixels(1, 1, [1, 2, 3, 4, 5]); end);

  var Img := TPixelImage.Create(3, 2);
  Check('crop width 0', procedure begin Img.Crop(0, 0, 0, 1); end);
  Check('crop height -1', procedure begin Img.Crop(0, 0, 1, -1); end);
  Check('crop left', procedure begin Img.Crop(-1, 0, 1, 1); end);
  Check('crop top', procedure begin Img.Crop(0, -1, 1, 1); end);
  Check('crop right', procedure begin Img.Crop(2, 0, 2, 1); end);
  Check('crop bottom', procedure begin Img.Crop(0, 1, 1, 2); end);
  Check('crop outside', procedure begin Img.Crop(MaxInt, MaxInt, 1, 1); end);
  Check('crop largest', procedure begin Img.Crop(1, 1, MaxInt, MaxInt); end);
  Check('read right', procedure begin WriteLn(Img.Colors[3, 0].R); end);
  Check('read left', procedure begin WriteLn(Img.Colors[-1, 1].R); end);
  Check('write below', procedure begin Img.Colors[0, 2] := TRgbaColor.Create(0, 0, 0); end);
  Check('row 2', procedure begin WriteLn(Img.RowStart(2)); end);
  Check('row -1', procedure begin WriteLn(Img.RowStart(-1)); end);

  var Empty := Default(TPixelImage);
  Check('empty crop', procedure begin Empty.Crop(0, 0, 1, 1); end);
  Check('empty rotate 90', procedure begin Empty.Rotate90; end);
  Check('empty rotate 180', procedure begin Empty.Rotate180; end);
  Check('empty rotate 270', procedure begin Empty.Rotate270; end);
  Check('empty flip horizontal', procedure begin Empty.FlipHorizontal; end);
  Check('empty flip vertical', procedure begin Empty.FlipVertical; end);
  Check('empty color', procedure begin WriteLn(Empty.Colors[0, 0].R); end);
  Check('empty row', procedure begin WriteLn(Empty.RowStart(0)); end);
end.
