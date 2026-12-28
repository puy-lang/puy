program ImagingResizeToFit;

// The size that ResizeToFit chooses, its arguments, and the errors of both functions
// (docs/spec/stdlib/Puy.Imaging/Resize.md 3 and 4).

uses
  Puy.Imaging,
  System.SysUtils;

procedure Fit(Width, Height, MaxWidth, MaxHeight: Integer);
begin
  var Img := TPixelImage.Create(Width, Height);
  var Fitted := Img.ResizeToFit(MaxWidth, MaxHeight, TResampling.Nearest);
  var Enlarged := Img.ResizeToFit(MaxWidth, MaxHeight, TResampling.Nearest, True);
  WriteLn(
    Width, 'x', Height, ' in ', MaxWidth, 'x', MaxHeight, ': ',
    Fitted.Width, 'x', Fitted.Height, ', enlarged ',
    Enlarged.Width, 'x', Enlarged.Height
  );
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
  Fit(400, 300, 100, 100);
  Fit(300, 400, 100, 100);
  Fit(400, 300, 100, 20);
  Fit(100, 50, 400, 400);
  Fit(100, 50, 100, 400);
  Fit(100, 50, 100, 50);
  Fit(100, 50, 400, 40);
  // Rounded to the nearest, a half up
  Fit(200, 101, 100, 100);
  Fit(300, 100, 100, 100);
  Fit(300, 101, 200, 200);
  // Never below one pixel
  Fit(5000, 1, 10, 10);
  Fit(1, 5000, 10, 10);
  // The largest frame, for images that keep their size
  WriteLn(TPixelImage.Create(3, 2).ResizeToFit(MaxInt, MaxInt).Width);
  WriteLn(TPixelImage.Create(30, 2).ResizeToFit(3, MaxInt).Height);

  var Img := TPixelImage.Create(2, 1);
  Img.Colors[0, 0] := TRgbaColor.Create(0, 0, 0);
  Img.Colors[1, 0] := TRgbaColor.Create(100, 100, 100);
  WriteLn('default: ', Img.ResizeToFit(1, 1).Colors[0, 0].R);
  WriteLn('Nearest: ', Img.ResizeToFit(1, 1, TResampling.Nearest).Colors[0, 0].R);

  Check('width 0', procedure begin Img.Resize(0, 1); end);
  Check('height -1', procedure begin Img.Resize(1, -1); end);
  Check('too many pixels', procedure begin Img.Resize(536870912, 1); end);
  Check('largest sides', procedure begin Img.Resize(MaxInt, MaxInt); end);
  Check('fit width 0', procedure begin Img.ResizeToFit(0, 1); end);
  Check('fit height -1', procedure begin Img.ResizeToFit(1, -1); end);
  Check('fit too many pixels', procedure begin Img.ResizeToFit(MaxInt, MaxInt, TResampling.Linear, True); end);

  var Empty := Default(TPixelImage);
  Check('empty', procedure begin Empty.Resize(1, 1); end);
  Check('empty with width 0', procedure begin Empty.Resize(0, 1); end);
  Check('empty fit', procedure begin Empty.ResizeToFit(1, 1); end);
end.
