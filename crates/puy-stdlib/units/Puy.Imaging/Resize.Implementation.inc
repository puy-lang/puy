// Works for Resize and ResizeToFit, whose name is Method
function TPixelImage.ResizeFor(
  const Method: string;
  Width, Height: Integer;
  Resampling: TResampling
): TPixelImage;
begin
  CheckNewImageSize(Method, Width, Height);
  // The same pixels, with the colors of the transparent ones, which the weighing loses
  if (Width = FWidth) and (Height = FHeight) then
    Exit(Clone);
  CheckMemory(ResizeMemory(FWidth, FHeight, Width, Height, Ord(Resampling)));
  Result := FromPixels(
    Width,
    Height,
    ResizePixels(FPixels, FWidth, Width, Height, Ord(Resampling))
  );
end;

function TPixelImage.Resize(
  Width, Height: Integer;
  Resampling: TResampling
): TPixelImage;
begin
  CheckNotEmpty('Resize');
  Result := ResizeFor('Resize', Width, Height, Resampling);
end;

function TPixelImage.ResizeToFit(
  MaxWidth, MaxHeight: Integer;
  Resampling: TResampling;
  Enlarge: Boolean
): TPixelImage;
begin
  CheckNotEmpty('ResizeToFit');
  CheckSides('ResizeToFit', MaxWidth, MaxHeight);
  var Width := FWidth;
  var Height := FHeight;
  if Enlarge or (Width > MaxWidth) or (Height > MaxHeight) then
  begin
    // The side that reaches its maximum first decides; the other one is rounded to the nearest.
    // The sides of an image are below 2^29, so that the products fit in an Int64
    if Int64(MaxWidth) * FHeight <= Int64(MaxHeight) * FWidth then
    begin
      Width := MaxWidth;
      Height := (2 * Int64(MaxWidth) * FHeight + FWidth) div (2 * Int64(FWidth));
    end
    else
    begin
      Width := (2 * Int64(MaxHeight) * FWidth + FHeight) div (2 * Int64(FHeight));
      Height := MaxHeight;
    end;
    if Width < 1 then
      Width := 1;
    if Height < 1 then
      Height := 1;
  end;
  Result := ResizeFor('ResizeToFit', Width, Height, Resampling);
end;
