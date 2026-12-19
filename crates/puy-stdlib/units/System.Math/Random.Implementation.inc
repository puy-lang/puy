// ===== Random numbers =====

// The span is counted in an Int64, so the full range of Integer does not overflow. An empty range
// raises before any value of the sequence is drawn.
function RandomRange(const AFrom, ATo: Integer): Integer;
var
  Span: Int64;
begin
  Span := Int64(ATo) - AFrom;
  if Span > 0 then
    Result := Integer(AFrom + Random(Span))
  else if Span < 0 then
    Result := Integer(ATo + Random(-Span))
  else
    raise EInvalidArgument.CreateFmt(
      'RandomRange: the range from %d up to %d is empty',
      [AFrom, ATo]
    );
end;

// One side of the Box-Muller transform, as TRandom.NextGaussian: two values of the sequence,
// U1 in (0, 1] and then U2 in [0, 1).
function RandG(Mean, StdDev: Double): Double;
var
  U1, U2: Double;
begin
  U1 := 1.0 - Random;
  U2 := Random;
  Result := Mean + StdDev * (Sqrt(-2.0 * Ln(U1)) * Cos(2.0 * Pi * U2));
end;

// EInvalidArgument for RandomFrom given an empty array (before any value of the sequence is drawn).
procedure CheckChoice(Count: Integer);
begin
  if Count = 0 then
    raise EInvalidArgument.Create('RandomFrom: the array is empty');
end;

function RandomFrom(const AValues: array of Integer): Integer;
begin
  CheckChoice(Length(AValues));
  Result := AValues[Random(Length(AValues))];
end;

function RandomFrom<T>(const AValues: array of T): T;
begin
  CheckChoice(Length(AValues));
  Result := AValues[Random(Length(AValues))];
end;
