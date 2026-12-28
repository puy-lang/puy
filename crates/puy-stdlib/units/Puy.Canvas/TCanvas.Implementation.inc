// Text in one line: each tab and line break is a space, as in the canvas of HTML
function OneLine(const Text: string): string;
begin
  Result := Text;
  for var C in [#9, #10, #12, #13] do
    if Result.IndexOf(C) >= 0 then
      Result := Result.Replace(C, ' ');
end;

{ TBitmapPicture }

constructor TBitmapPicture.Create(const Image: TPixelImage);
begin
  inherited Create;
  if Image.Width = 0 then
    raise EArgumentException.Create('TBitmapPicture.Create: the image is empty');
  FImage := Image;
end;

function TBitmapPicture.GetWidth: Double;
begin
  Result := FImage.Width;
end;

function TBitmapPicture.GetHeight: Double;
begin
  Result := FImage.Height;
end;

procedure TBitmapPicture.Draw(const Canvas: TCanvas; const Dest: TRectD);
begin
  Canvas.DrawImage(Self, Dest);
end;

function TBitmapPicture.Prepared(const Kind: string): TRefObject;
begin
  if FPreparedKind = Kind then
    Result := FPrepared
  else
    Result := nil;
end;

procedure TBitmapPicture.Prepare(const Kind: string; const Form: TRefObject);
begin
  FPreparedKind := Kind;
  FPrepared := Form;
end;

{ TCanvasBackend }

procedure TCanvasBackend.Flush;
begin
end;

function TCanvasBackend.PixelScale: Double;
begin
  Result := 1;
end;

{ TCanvas }

constructor TCanvas.Create(const Backend: TCanvasBackend);
begin
  inherited Create;
  if Backend = nil then
    raise EArgumentNilException.Create('TCanvas.Create: the backend is nil');
  FBackend := Backend;
  FFill := TPaint.Solid($000000FF);
  FStroke := FFill;
  FLine := TLineStyle.Create(1);
  FFont := TFont.Create('sans-serif', 10);
  FAlign := TTextAlign.Left;
  FAlpha := 1;
  FSmooth := True;
end;

procedure TCanvas.Save;
begin
  if FSavedCount = Length(FSaved) then
    SetLength(FSaved, 4 + 2 * FSavedCount);
  var Now := Default(TState);
  Now.Fill := FFill;
  Now.Stroke := FStroke;
  Now.Line := FLine;
  Now.Font := FFont;
  Now.Align := FAlign;
  Now.Alpha := FAlpha;
  Now.Smooth := FSmooth;
  FSaved[FSavedCount] := Now;
  Inc(FSavedCount);
  FBackend.Save;
end;

procedure TCanvas.Restore;
begin
  if FSavedCount = FSavedFloor then
    Exit;
  Dec(FSavedCount);
  var Was := FSaved[FSavedCount];
  FFill := Was.Fill;
  FStroke := Was.Stroke;
  FLine := Was.Line;
  FFont := Was.Font;
  FAlign := Was.Align;
  FAlpha := Was.Alpha;
  FSmooth := Was.Smooth;
  FBackend.Restore;
end;

procedure TCanvas.Translate(const X, Y: Double);
begin
  Transform(TMatrix2D.Create(1, 0, 0, 1, X, Y));
end;

procedure TCanvas.Scale(const X, Y: Double);
begin
  Transform(TMatrix2D.Create(X, 0, 0, Y, 0, 0));
end;

procedure TCanvas.Rotate(const Angle: Double);
begin
  if not IsFinite([Angle]) then
    Exit;
  var S := Sin(Angle);
  var C := Cos(Angle);
  Transform(TMatrix2D.Create(C, S, -S, C, 0, 0));
end;

procedure TCanvas.Transform(const Matrix: TMatrix2D);
begin
  if IsFinite([Matrix.A, Matrix.B, Matrix.C, Matrix.D, Matrix.E, Matrix.F]) then
    FBackend.Transform(Matrix);
end;

procedure TCanvas.Clip(const Path: TPath2D; Rule: TFillRule);
begin
  FBackend.Clip(Path, Rule);
end;

procedure TCanvas.ClipRect(const X, Y, Width, Height: Double);
begin
  var Path := TPath2D.Create;
  Path.Rect(X, Y, Width, Height);
  Clip(Path);
end;

procedure TCanvas.Fill(const Path: TPath2D; Rule: TFillRule);
begin
  if not FFill.IsEmpty then
    FBackend.Fill(Path, Rule, FFill, FAlpha);
end;

procedure TCanvas.Stroke(const Path: TPath2D);
begin
  // A path of one command is a point (a Line or a StrokeRect without a length): not drawn, though
  // a backend might draw the round ends of a line there
  if (Path.FOpCount > 1) and (FLine.Width > 0) and not FStroke.IsEmpty then
    FBackend.Stroke(Path, FLine, FStroke, FAlpha);
end;

procedure TCanvas.FillRect(const X, Y, Width, Height: Double);
begin
  var Path := TPath2D.Create;
  Path.Rect(X, Y, Width, Height);
  Fill(Path);
end;

procedure TCanvas.StrokeRect(const X, Y, Width, Height: Double);
begin
  // As in the canvas of HTML, a flat one is a line, with the ends of a line
  if (Width = 0) or (Height = 0) then
  begin
    Line(X, Y, X + Width, Y + Height);
    Exit;
  end;
  var Path := TPath2D.Create;
  Path.Rect(X, Y, Width, Height);
  Stroke(Path);
end;

procedure TCanvas.Line(const X0, Y0, X1, Y1: Double);
begin
  var Path := TPath2D.Create;
  Path.MoveTo(X0, Y0);
  Path.LineTo(X1, Y1);
  Stroke(Path);
end;

procedure TCanvas.FillText(const Text: string; const X, Y: Double);
begin
  if IsFinite([X, Y]) and not FFill.IsEmpty then
    FBackend.FillText(
      OneLine(Text),
      X,
      Y,
      FAlign,
      FFont,
      FFill,
      FAlpha
    );
end;

function TCanvas.MeasureText(const Text: string): TTextMetrics;
begin
  Result := FBackend.MeasureText(OneLine(Text), FFont);
end;

procedure TCanvas.DrawImage(const Image: TBitmapPicture; const X, Y: Double);
begin
  DrawImage(Image, TRectD.Create(X, Y, Image.Width, Image.Height));
end;

procedure TCanvas.DrawImage(const Image: TBitmapPicture; const Dest: TRectD);
begin
  DrawImage(Image, TRectD.Create(0, 0, Image.Width, Image.Height), Dest);
end;

// The same part of an axis with a length that is not negative
procedure MakePositive(var Start, Size: Double);
begin
  if Size < 0 then
  begin
    Start := Start + Size;
    Size := -Size;
  end;
end;

// The part from Start of the length Size of a source as long as Limit, and where it goes: both
// made positive, and cut to what the source has. False when nothing is left
function FitSpan(var Start, Size, DestStart, DestSize: Double; const Limit: Double): Boolean;
begin
  MakePositive(Start, Size);
  MakePositive(DestStart, DestSize);
  var First := Max(Start, 0);
  var Last := Min(Start + Size, Limit);
  if not ((Last > First) and (DestSize > 0)) then
    Exit(False);
  if (First > Start) or (Last < Start + Size) then
  begin
    var Ratio := DestSize / Size;
    DestStart := DestStart + (First - Start) * Ratio;
    DestSize := (Last - First) * Ratio;
    Start := First;
    Size := Last - First;
  end;
  Result := True;
end;

procedure TCanvas.DrawImage(const Image: TBitmapPicture; const Source, Dest: TRectD);
begin
  if not IsFinite([
    Source.X,
    Source.Y,
    Source.Width,
    Source.Height,
    Dest.X,
    Dest.Y,
    Dest.Width,
    Dest.Height
  ]) then
    Exit;
  var S := Source;
  var D := Dest;
  if FitSpan(S.X, S.Width, D.X, D.Width, Image.Width) and
      FitSpan(S.Y, S.Height, D.Y, D.Height, Image.Height) then
    FBackend.DrawBitmap(Image, S, D, FSmooth, FAlpha);
end;

procedure TCanvas.DrawPicture(const Picture: IPicture; const Dest: TRectD);
begin
  if not IsFinite([Dest.X, Dest.Y, Dest.Width, Dest.Height]) then
    Exit;
  var Upright := Dest;
  MakePositive(Upright.X, Upright.Width);
  MakePositive(Upright.Y, Upright.Height);
  var Floor := FSavedFloor;
  Save;
  FSavedFloor := FSavedCount;
  try
    Picture.Draw(Self, Upright);
  finally
    // Also what the picture saved without restoring it
    FSavedFloor := FSavedFloor - 1;
    while FSavedCount > FSavedFloor do
      Restore;
    FSavedFloor := Floor;
  end;
end;

procedure TCanvas.Flush;
begin
  FBackend.Flush;
end;

procedure TCanvas.SetFillColor(const Value: TRgbaColor);
begin
  FFill := TPaint.Solid(Value);
end;

procedure TCanvas.SetStrokeColor(const Value: TRgbaColor);
begin
  FStroke := TPaint.Solid(Value);
end;

function TCanvas.GetLineStyle: TLineStyle;
begin
  Result := FLine;
  Result.Dash := GetLineDash;
end;

procedure TCanvas.SetLineStyle(const Value: TLineStyle);
begin
  // All are checked before any is changed
  var Before := FLine;
  try
    SetLineWidth(Value.Width);
    SetMiterLimit(Value.MiterLimit);
    SetLineDash(Value.Dash);
    SetLineDashOffset(Value.DashOffset);
  except
    FLine := Before;
    raise;
  end;
  FLine.Cap := Value.Cap;
  FLine.Join := Value.Join;
end;

function TCanvas.GetLineWidth: Double;
begin
  Result := FLine.Width;
end;

procedure TCanvas.SetLineWidth(const Value: Double);
begin
  if not IsFinite([Value]) or (Value < 0) then
    raise EArgumentException.Create('TCanvas: the width of the line is negative or not finite');
  FLine.Width := Value;
end;

function TCanvas.GetLineCap: TLineCap;
begin
  Result := FLine.Cap;
end;

procedure TCanvas.SetLineCap(Value: TLineCap);
begin
  FLine.Cap := Value;
end;

function TCanvas.GetLineJoin: TLineJoin;
begin
  Result := FLine.Join;
end;

procedure TCanvas.SetLineJoin(Value: TLineJoin);
begin
  FLine.Join := Value;
end;

function TCanvas.GetMiterLimit: Double;
begin
  Result := FLine.MiterLimit;
end;

procedure TCanvas.SetMiterLimit(const Value: Double);
begin
  if not IsFinite([Value]) or (Value <= 0) then
    raise EArgumentException.Create('TCanvas: the miter limit is not positive and finite');
  FLine.MiterLimit := Value;
end;

function TCanvas.GetLineDash: TArray<Double>;
begin
  // A copy: a change to it must not reach the lines drawn before
  Result := Copy(FLine.Dash);
end;

procedure TCanvas.SetLineDash(const Value: TArray<Double>);
begin
  var Total := 0.0;
  for var N in Value do
  begin
    if not IsFinite([N]) or (N < 0) then
      raise EArgumentException.Create('TCanvas: a dash of the line is negative or not finite');
    Total := Total + N;
  end;
  // As in the canvas of HTML: dashes without a length are no dashes, and an odd number of them is
  // gone through twice, so that a backend always has them in pairs
  if Total = 0 then
    FLine.Dash := nil
  else if Odd(Length(Value)) then
    FLine.Dash := Value + Value
  else
    FLine.Dash := Copy(Value);
end;

function TCanvas.GetLineDashOffset: Double;
begin
  Result := FLine.DashOffset;
end;

procedure TCanvas.SetLineDashOffset(const Value: Double);
begin
  if not IsFinite([Value]) then
    raise EArgumentException.Create('TCanvas: the offset of the dashes is not finite');
  FLine.DashOffset := Value;
end;

procedure TCanvas.SetFont(const Value: TFont);
begin
  if not IsFinite([Value.Size]) or (Value.Size <= 0) then
    raise EArgumentException.Create('TCanvas: the size of the font is not positive and finite');
  if (Value.Weight < 1) or (Value.Weight > 1000) then
    raise EArgumentException.Create('TCanvas: the weight of the font is not from 1 to 1000');
  FFont := Value;
end;

procedure TCanvas.SetGlobalAlpha(const Value: Double);
begin
  if not ((Value >= 0) and (Value <= 1)) then
    raise EArgumentException.Create('TCanvas: the opacity is not from 0 to 1');
  FAlpha := Value;
end;

function TCanvas.GetPixelScale: Double;
begin
  Result := FBackend.PixelScale;
end;
