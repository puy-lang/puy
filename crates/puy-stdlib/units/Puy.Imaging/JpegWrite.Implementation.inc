const
  DefaultJpegQuality = 85;
  // The largest width and height that the format can hold
  MaxJpegSide = 65535;

function TPixelImage.EncodeJpeg(Quality: Integer): TBytes;
begin
  var Options := Default(TJpegOptions);
  Options.Quality := Quality;
  Result := EncodeJpeg(Options);
end;

function TPixelImage.EncodeJpeg(const Options: TJpegOptions): TBytes;
begin
  CheckNotEmpty('EncodeJpeg');
  if (Options.Quality < 0) or (Options.Quality > 100) then
    raise EArgumentOutOfRangeException.CreateFmt(
      'TPixelImage.EncodeJpeg: the quality %d is not 1 to 100',
      [Options.Quality]
    );
  if (FWidth > MaxJpegSide) or (FHeight > MaxJpegSide) then
    raise EImageTooLargeError.CreateFmt(
      'TPixelImage.EncodeJpeg: a JPEG cannot hold an image of %d x %d (%d a side)',
      [FWidth, FHeight, MaxJpegSide]
    );

  var Settings := Default(TJpegSettings);
  Settings.Quality := Options.Quality;
  if Settings.Quality = 0 then
    Settings.Quality := DefaultJpegQuality;
  Settings.FullColors := Options.FullColors;
  var Background := TRgbaColor.Create(255, 255, 255);
  if Options.Background.HasValue then
    Background := Options.Background.Value;
  Settings.Red := Background.R;
  Settings.Green := Background.G;
  Settings.Blue := Background.B;

  // The first time over the image tells how large the file gets
  CheckMemory(JpegPlanMemory(FWidth, Options.FullColors));
  var Plan := PlanJpeg(FPixels, FWidth, Settings);
  CheckMemory(Plan.Memory);
  Result := EncodeJpegPixels(FPixels, FWidth, Settings, Plan);
end;
