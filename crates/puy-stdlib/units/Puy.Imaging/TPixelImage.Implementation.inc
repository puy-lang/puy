const
  // The bytes of a pixel: R, G, B, A
  PixelSize = 4;

// Raises unless each side is 1 or more
procedure CheckSides(const Method: string; Width, Height: Integer);
begin
  if (Width < 1) or (Height < 1) then
    raise EArgumentOutOfRangeException.CreateFmt(
      'TPixelImage.%s: the size %d x %d is not 1 x 1 or more',
      [Method, Width, Height]
    );
end;

// Raises unless an image of Width by Height pixels can be made: each side is 1 or more, and the
// pixels fit in one TBytes
procedure CheckNewImageSize(const Method: string; Width, Height: Integer);
begin
  CheckSides(Method, Width, Height);
  if Int64(Width) * Height > MaxInt div PixelSize then
    raise EArgumentOutOfRangeException.CreateFmt(
      'TPixelImage.%s: the pixels of %d x %d do not fit in one TBytes',
      [Method, Width, Height]
    );
end;

procedure TPixelImage.CheckNotEmpty(const Method: string);
begin
  if FWidth = 0 then
    raise EInvalidOperation.CreateFmt('TPixelImage.%s: the image is empty', [Method]);
end;

function TPixelImage.ColorStart(X, Y: Integer): Integer;
begin
  if (X < 0) or (X >= FWidth) or (Y < 0) or (Y >= FHeight) then
    raise EArgumentOutOfRangeException.CreateFmt(
      'TPixelImage.Colors: (%d, %d) is outside the image of %d x %d',
      [X, Y, FWidth, FHeight]
    );
  Result := (Y * FWidth + X) * PixelSize;
end;

function TPixelImage.GetColor(X, Y: Integer): TRgbaColor;
begin
  var I := ColorStart(X, Y);
  Result := TRgbaColor.Create(FPixels[I], FPixels[I + 1], FPixels[I + 2], FPixels[I + 3]);
end;

procedure TPixelImage.SetColor(X, Y: Integer; const Value: TRgbaColor);
begin
  var I := ColorStart(X, Y);
  FPixels[I] := Value.R;
  FPixels[I + 1] := Value.G;
  FPixels[I + 2] := Value.B;
  FPixels[I + 3] := Value.A;
end;

class function TPixelImage.Create(Width, Height: Integer): TPixelImage;
begin
  CheckNewImageSize('Create', Width, Height);
  Result := Default(TPixelImage);
  SetLength(Result.FPixels, Width * Height * PixelSize);
  Result.FWidth := Width;
  Result.FHeight := Height;
end;

class function TPixelImage.FromPixels(
  Width, Height: Integer;
  const Pixels: TBytes
): TPixelImage;
begin
  CheckNewImageSize('FromPixels', Width, Height);
  if Length(Pixels) <> Width * Height * PixelSize then
    raise EArgumentException.CreateFmt(
      'TPixelImage.FromPixels: %d x %d pixels are %d bytes, not %d',
      [Width, Height, Width * Height * PixelSize, Length(Pixels)]
    );
  Result := Default(TPixelImage);
  Result.FPixels := Pixels;
  Result.FWidth := Width;
  Result.FHeight := Height;
end;

function TPixelImage.Crop(X, Y, Width, Height: Integer): TPixelImage;
begin
  CheckNotEmpty('Crop');
  if (Width < 1) or
      (Height < 1) or
      (X < 0) or
      (Y < 0) or
      (Width > FWidth - X) or
      (Height > FHeight - Y) then
    raise EArgumentOutOfRangeException.CreateFmt(
      'TPixelImage.Crop: the area of %d x %d at (%d, %d) is not inside the image of %d x %d',
      [Width, Height, X, Y, FWidth, FHeight]
    );
  CheckMemory(Width * Height * PixelSize);
  Result :=
      FromPixels(Width, Height, CropPixels(FPixels, FWidth, X, Y, Width, Height));
end;

function TPixelImage.Rotate90: TPixelImage;
begin
  CheckNotEmpty('Rotate90');
  CheckMemory(Length(FPixels));
  Result := FromPixels(FHeight, FWidth, RotatePixels(FPixels, FWidth, 1));
end;

function TPixelImage.Rotate180: TPixelImage;
begin
  CheckNotEmpty('Rotate180');
  CheckMemory(Length(FPixels));
  Result := FromPixels(FWidth, FHeight, RotatePixels(FPixels, FWidth, 2));
end;

function TPixelImage.Rotate270: TPixelImage;
begin
  CheckNotEmpty('Rotate270');
  CheckMemory(Length(FPixels));
  Result := FromPixels(FHeight, FWidth, RotatePixels(FPixels, FWidth, 3));
end;

function TPixelImage.FlipHorizontal: TPixelImage;
begin
  CheckNotEmpty('FlipHorizontal');
  CheckMemory(Length(FPixels));
  Result := FromPixels(FWidth, FHeight, FlipPixels(FPixels, FWidth, False));
end;

function TPixelImage.FlipVertical: TPixelImage;
begin
  CheckNotEmpty('FlipVertical');
  CheckMemory(Length(FPixels));
  Result := FromPixels(FWidth, FHeight, FlipPixels(FPixels, FWidth, True));
end;

function TPixelImage.Clone: TPixelImage;
begin
  Result := Self;
  Result.FPixels := Copy(FPixels);
end;

function TPixelImage.RowStart(Y: Integer): Integer;
begin
  if (Y < 0) or (Y >= FHeight) then
    raise EArgumentOutOfRangeException.CreateFmt(
      'TPixelImage.RowStart: %d is outside the %d rows of the image',
      [Y, FHeight]
    );
  Result := Y * FWidth * PixelSize;
end;
