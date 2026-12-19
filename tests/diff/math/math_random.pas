program MathRandom;

// RandomRange, RandG and RandomFrom of System.Math. The sequence of Random differs between
// implementations, so only what does not depend on it is written: the range of the values (a
// reversed range is the same range), RandG with a zero or negative standard deviation, and the
// elements RandomFrom picks from arrays held in variables.

uses
  System.SysUtils, System.Math;

procedure Range(A, B: Integer);
var
  I, V, Lo, Hi: Integer;
  Inside: Boolean;
begin
  Lo := MaxInt;
  Hi := -MaxInt;
  Inside := True;
  for I := 1 to 2000 do
  begin
    V := RandomRange(A, B);
    if (V < Min(A, B)) or (V >= Max(A, B)) then
      Inside := False;
    if V < Lo then
      Lo := V;
    if V > Hi then
      Hi := V;
  end;
  WriteLn('RandomRange(', A, ', ', B, '): ', Inside, ' ', Lo, '..', Hi);
end;

procedure Wide(A, B: Integer);
var
  I, V: Integer;
  Inside: Boolean;
begin
  Inside := True;
  for I := 1 to 2000 do
  begin
    V := RandomRange(A, B);
    if (V < Min(A, B)) or (V >= Max(A, B)) then
      Inside := False;
  end;
  WriteLn('RandomRange(', A, ', ', B, '): ', Inside);
end;

var
  I: Integer;
  Ints: TArray<Integer>;
  Bigs: TArray<Int64>;
  Reals: TArray<Double>;
  N, LoI, HiI: Integer;
  L: Int64;
  D, G: Double;
  Inside, Finite: Boolean;
begin
  RandSeed := 1;
  Range(5, 10);
  Range(10, 5);
  Range(-3, 3);
  Range(3, -3);
  Range(0, 1);
  Range(1, 0);
  Wide(-2147483647, 2147483647);
  Wide(2147483647, -2147483647);
  Wide(-2147483647 - 1, 2147483647);

  WriteLn('RandG(10, 0): ', RandG(10, 0):0:3);
  Finite := True;
  for I := 1 to 1000 do
  begin
    G := RandG(0, -1);
    if IsNan(G) or IsInfinite(G) then
      Finite := False;
  end;
  WriteLn('RandG(0, -1): ', Finite);

  SetLength(Ints, 3);
  Ints[0] := 3;
  Ints[1] := 5;
  Ints[2] := 7;
  LoI := MaxInt;
  HiI := -MaxInt;
  Inside := True;
  for I := 1 to 1000 do
  begin
    N := RandomFrom(Ints);
    if (N <> 3) and (N <> 5) and (N <> 7) then
      Inside := False;
    if N < LoI then
      LoI := N;
    if N > HiI then
      HiI := N;
  end;
  WriteLn('Integer: ', Inside, ' ', LoI, '..', HiI);

  SetLength(Bigs, 2);
  Bigs[0] := 10000000000;
  Bigs[1] := 20000000000;
  Inside := True;
  for I := 1 to 1000 do
  begin
    L := RandomFrom(Bigs);
    if (L <> 10000000000) and (L <> 20000000000) then
      Inside := False;
  end;
  WriteLn('Int64: ', Inside);

  SetLength(Reals, 2);
  Reals[0] := 1.5;
  Reals[1] := 2.5;
  Inside := True;
  for I := 1 to 1000 do
  begin
    D := RandomFrom(Reals);
    if (D <> 1.5) and (D <> 2.5) then
      Inside := False;
  end;
  WriteLn('Double: ', Inside);

  SetLength(Ints, 1);
  Ints[0] := 42;
  WriteLn('one element: ', RandomFrom(Ints));
end.
