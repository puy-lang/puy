{ TPath2D }

function TPath2D.Add(Op: TPathOp; Numbers: Integer): Integer;
begin
  if FOpCount = Length(FOps) then
    SetLength(FOps, 8 + 2 * FOpCount);
  FOps[FOpCount] := Byte(Ord(Op));
  Inc(FOpCount);
  Result := FPointCount;
  if Result + Numbers > Length(FPoints) then
    SetLength(FPoints, 16 + 2 * Result);
  FPointCount := Result + Numbers;
end;

procedure TPath2D.MoveTo(const X, Y: Double);
begin
  var At := Add(TPathOp.MoveTo, 2);
  FPoints[At] := X;
  FPoints[At + 1] := Y;
  FStartX := X;
  FStartY := Y;
  FX := X;
  FY := Y;
end;

procedure TPath2D.LineTo(const X, Y: Double);
begin
  // As in the canvas of HTML, a path that begins with a line begins where that line ends
  if FOpCount = 0 then
  begin
    MoveTo(X, Y);
    Exit;
  end;
  // The canvas of HTML draws nothing for a line without a length; others draw its round ends
  if (X = FX) and (Y = FY) then
    Exit;
  var At := Add(TPathOp.LineTo, 2);
  FPoints[At] := X;
  FPoints[At + 1] := Y;
  FX := X;
  FY := Y;
end;

procedure TPath2D.QuadTo(const CX, CY, X, Y: Double);
begin
  if FOpCount = 0 then
    MoveTo(CX, CY);
  var At := Add(TPathOp.QuadTo, 4);
  FPoints[At] := CX;
  FPoints[At + 1] := CY;
  FPoints[At + 2] := X;
  FPoints[At + 3] := Y;
  FX := X;
  FY := Y;
end;

procedure TPath2D.CurveTo(const C1X, C1Y, C2X, C2Y, X, Y: Double);
begin
  if FOpCount = 0 then
    MoveTo(C1X, C1Y);
  var At := Add(TPathOp.CurveTo, 6);
  FPoints[At] := C1X;
  FPoints[At + 1] := C1Y;
  FPoints[At + 2] := C2X;
  FPoints[At + 3] := C2Y;
  FPoints[At + 4] := X;
  FPoints[At + 5] := Y;
  FX := X;
  FY := Y;
end;

procedure TPath2D.Close;
begin
  // Nothing to close: a point alone is not drawn
  if (FOpCount = 0) or (TPathOp(FOps[FOpCount - 1]) in [TPathOp.MoveTo, TPathOp.Close]) then
    Exit;
  Add(TPathOp.Close, 0);
  FX := FStartX;
  FY := FStartY;
end;

procedure TPath2D.Rect(const X, Y, Width, Height: Double);
begin
  MoveTo(X, Y);
  LineTo(X + Width, Y);
  LineTo(X + Width, Y + Height);
  LineTo(X, Y + Height);
  Close;
end;

procedure TPath2D.RoundRect(const X, Y, Width, Height, Radius: Double);
const
  // How far the control points of a quarter of a circle are from its ends, in radiuses
  Handle = 0.5522847498;
begin
  if Radius < 0 then
    raise EArgumentException.Create('TPath2D.RoundRect: the radius is negative');
  if not IsFinite([X, Y, Width, Height, Radius]) then
  begin
    // No backend draws a path with such a point
    MoveTo(NaN, NaN);
    Exit;
  end;
  var R := Min(Radius, Min(Abs(Width), Abs(Height)) / 2);
  if R = 0 then
  begin
    Rect(X, Y, Width, Height);
    Exit;
  end;
  // To the inside also when a size is negative
  var RX := R;
  if Width < 0 then
    RX := -R;
  var RY := R;
  if Height < 0 then
    RY := -R;
  var OX := RX * (1 - Handle);
  var OY := RY * (1 - Handle);
  var Right := X + Width;
  var Bottom := Y + Height;
  MoveTo(X + RX, Y);
  LineTo(Right - RX, Y);
  CurveTo(Right - OX, Y, Right, Y + OY, Right, Y + RY);
  LineTo(Right, Bottom - RY);
  CurveTo(Right, Bottom - OY, Right - OX, Bottom, Right - RX, Bottom);
  LineTo(X + RX, Bottom);
  CurveTo(X + OX, Bottom, X, Bottom - OY, X, Bottom - RY);
  LineTo(X, Y + RY);
  CurveTo(X, Y + OY, X + OX, Y, X + RX, Y);
  Close;
end;

procedure TPath2D.Arc(
  const CX, CY, Radius, StartAngle, EndAngle: Double;
  CounterClockwise: Boolean
);
const
  Turn = 2 * Pi;
begin
  if Radius < 0 then
    raise EArgumentException.Create('TPath2D.Arc: the radius is negative');
  if not IsFinite([CX, CY, Radius, StartAngle, EndAngle]) then
  begin
    // No backend draws a path with such a point
    LineTo(NaN, NaN);
    Exit;
  end;
  // How far around in the direction asked for. As in the canvas of HTML, an end that is in the
  // other direction is reached the long way
  var Sweep := EndAngle - StartAngle;
  if CounterClockwise then
    Sweep := -Sweep;
  if Sweep >= Turn then
    Sweep := Turn
  else if Sweep < 0 then
    Sweep := Turn + Sweep + Int(-Sweep / Turn) * Turn;
  // Angles too large to tell their difference may leave more than a turn, or less than none
  Sweep := EnsureRange(Sweep, 0, Turn);
  if CounterClockwise then
    Sweep := -Sweep;
  var X := CX + Radius * Cos(StartAngle);
  var Y := CY + Radius * Sin(StartAngle);
  LineTo(X, Y);
  if (Sweep = 0) or (Radius = 0) then
    Exit;
  // One curve for each quarter: the radius is off by less than 0.03%
  var Count := Max(1, Ceil(Abs(Sweep) / (Pi / 2) - 1E-9));
  var Step := Sweep / Count;
  var K := 4 / 3 * Tan(Step / 4) * Radius;
  for var I := 0 to Count - 1 do
  begin
    var A := StartAngle + Step * I;
    var B := A + Step;
    var EX := CX + Radius * Cos(B);
    var EY := CY + Radius * Sin(B);
    CurveTo(X - K * Sin(A), Y + K * Cos(A), EX + K * Sin(B), EY - K * Cos(B), EX, EY);
    X := EX;
    Y := EY;
  end;
end;

procedure TPath2D.Append(const Path: TPath2D);
begin
  if Path.FOpCount = 0 then
    Exit;
  // Taken first: Path may be this path
  var OpCount := Path.FOpCount;
  var PointCount := Path.FPointCount;
  if FOpCount + OpCount > Length(FOps) then
    SetLength(FOps, 2 * FOpCount + OpCount);
  for var I := 0 to OpCount - 1 do
    FOps[FOpCount + I] := Path.FOps[I];
  if FPointCount + PointCount > Length(FPoints) then
    SetLength(FPoints, 2 * FPointCount + PointCount);
  for var I := 0 to PointCount - 1 do
    FPoints[FPointCount + I] := Path.FPoints[I];
  Inc(FOpCount, OpCount);
  Inc(FPointCount, PointCount);
  FStartX := Path.FStartX;
  FStartY := Path.FStartY;
  FX := Path.FX;
  FY := Path.FY;
end;

procedure TPath2D.Clear;
begin
  // New arrays, not the same ones again: Ops and Points may have given these away
  FOps := nil;
  FPoints := nil;
  FOpCount := 0;
  FPointCount := 0;
end;

function TPath2D.Clone: TPath2D;
begin
  Result := TPath2D.Create;
  // The arrays are full after this, so that the next command added to either path moves that
  // path to arrays of its own
  Result.FOps := Ops;
  Result.FPoints := Points;
  Result.FOpCount := FOpCount;
  Result.FPointCount := FPointCount;
  Result.FStartX := FStartX;
  Result.FStartY := FStartY;
  Result.FX := FX;
  Result.FY := FY;
end;

function TPath2D.IsEmpty: Boolean;
begin
  Result := FOpCount = 0;
end;

function TPath2D.Ops: TBytes;
begin
  if Length(FOps) <> FOpCount then
    SetLength(FOps, FOpCount);
  Result := FOps;
end;

function TPath2D.Points: TArray<Double>;
begin
  if Length(FPoints) <> FPointCount then
    SetLength(FPoints, FPointCount);
  Result := FPoints;
end;
