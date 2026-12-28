program DumpInlineMoves;

{$Q-}{$R-}
// The variables of an inlined routine are computed in their own registers, as those of a routine
// that is not inlined (rule 4; design/vm.md 3.15): the inlined loop holds the instructions of
// `Compute` itself and no `Move`, also inside a `try` of the caller. A parameter the routine
// writes is one of them.

function Compute(N: Integer): Integer;
var
  I, X: Integer;
begin
  Result := 0;
  X := 1;
  for I := 1 to N do
  begin
    X := (X * 75 + 74) and $FFFF;
    if X and 1 = 0 then
      Result := Result + X mod 100
    else
      Result := Result - I mod 7;
  end;
end;

function Digits(N: Integer): Integer;
begin
  Result := 0;
  while N > 0 do
  begin
    Result := Result + (N mod 10) * 3;
    N := (N - 1) div 10;
  end;
end;

begin
  WriteLn(Compute(1000));
  try
    WriteLn(Compute(10));
  finally
    WriteLn(Digits(98765));
  end;
end.
