function IsFinite(const Values: array of Double): Boolean;
begin
  for var N in Values do
    if IsNan(N) or IsInfinite(N) then
      Exit(False);
  Result := True;
end;

constructor TRectD.Create(const X, Y, Width, Height: Double);
begin
  Self.X := X;
  Self.Y := Y;
  Self.Width := Width;
  Self.Height := Height;
end;

constructor TMatrix2D.Create(const A, B, C, D, E, F: Double);
begin
  Self.A := A;
  Self.B := B;
  Self.C := C;
  Self.D := D;
  Self.E := E;
  Self.F := F;
end;

{ TPaint }

class function TPaint.Solid(const Color: TRgbaColor): TPaint;
begin
  Result := Default(TPaint);
  Result.FColor := Color;
end;

procedure TPaint.SetStops(const Offsets: TArray<Double>; const Colors: TArray<TRgbaColor>);
begin
  if not IsFinite(FPoints) then
    raise EArgumentException.Create('TPaint: a coordinate of the gradient is not finite');
  if Length(Offsets) <> Length(Colors) then
    raise EArgumentException.Create(
      Format('TPaint: %d offsets for %d colors', [Length(Offsets), Length(Colors)])
    );
  for var N in Offsets do
    if not ((N >= 0) and (N <= 1)) then
      raise EArgumentException.Create('TPaint: an offset is not from 0 to 1');
  // Copies: a change to the arrays of the caller does not get around the checks
  FOffsets := Copy(Offsets);
  FColors := Copy(Colors);
  // In the order of the offsets, those of the same offset as they were given
  for var I := 1 to High(FOffsets) do
  begin
    var Offset := FOffsets[I];
    var Color := FColors[I];
    var J := I;
    while (J > 0) and (FOffsets[J - 1] > Offset) do
    begin
      FOffsets[J] := FOffsets[J - 1];
      FColors[J] := FColors[J - 1];
      Dec(J);
    end;
    FOffsets[J] := Offset;
    FColors[J] := Color;
  end;
end;

function TPaint.IsEmpty: Boolean;
begin
  if FKind = TPaintKind.Solid then
    Exit(False);
  if FColors = nil then
    Exit(True);
  // The second half of the points is where it ends
  var Half := Length(FPoints) div 2;
  for var I := 0 to Half - 1 do
    if FPoints[I] <> FPoints[Half + I] then
      Exit(False);
  Result := True;
end;

function TPaint.GetPoints: TArray<Double>;
begin
  Result := Copy(FPoints);
end;

function TPaint.GetOffsets: TArray<Double>;
begin
  Result := Copy(FOffsets);
end;

function TPaint.GetColors: TArray<TRgbaColor>;
begin
  Result := Copy(FColors);
end;

class function TPaint.Linear(
  const X0, Y0, X1, Y1: Double;
  const Offsets: TArray<Double>;
  const Colors: TArray<TRgbaColor>
): TPaint;
begin
  Result := Default(TPaint);
  Result.FKind := TPaintKind.Linear;
  Result.FPoints := [X0, Y0, X1, Y1];
  Result.SetStops(Offsets, Colors);
end;

class function TPaint.Radial(
  const X0, Y0, R0, X1, Y1, R1: Double;
  const Offsets: TArray<Double>;
  const Colors: TArray<TRgbaColor>
): TPaint;
begin
  Result := Default(TPaint);
  Result.FKind := TPaintKind.Radial;
  Result.FPoints := [X0, Y0, R0, X1, Y1, R1];
  Result.SetStops(Offsets, Colors);
  if (R0 < 0) or (R1 < 0) then
    raise EArgumentException.Create('TPaint: a radius is negative');
end;

constructor TLineStyle.Create(const Width: Double);
begin
  Self.Width := Width;
  Cap := TLineCap.Butt;
  Join := TLineJoin.Miter;
  MiterLimit := 10;
  Dash := nil;
  DashOffset := 0;
end;

constructor TFont.Create(const Families: string; const Size: Double; Weight: Integer);
begin
  Self.Families := Families;
  Self.Size := Size;
  Self.Weight := Weight;
  Italic := False;
end;
