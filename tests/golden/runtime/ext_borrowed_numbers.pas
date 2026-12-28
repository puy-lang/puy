// puy-test: test-ext
program ExtBorrowedNumbers;

// Arrays of numbers passed to an extension (docs/spec/extensions.md 3): a function reads the
// elements where the array holds them, so it sees every change made before the call; one that
// calls back reads a copy, so a callback may change the array.

uses
  System.SysUtils, TestExt;

var
  A, R: TArray<Integer>;
  S: TArray<Single>;
  U: TArray<UInt64>;

function Text(const A: TArray<Integer>): string;
begin
  Result := '';
  for var X in A do
    Result := Result + ' ' + IntToStr(X);
end;

begin
  A := CountUp(4);
  WriteLn(SumInts(A));
  A[0] := -10;
  WriteLn(SumInts(A));
  var Other := A;
  Other[1] := 20;
  WriteLn(SumInts(A));
  SetLength(A, 2);
  WriteLn(SumInts(A), ' ', SumInts(Other));

  // The array a function gave is an ordinary one
  R := CountUp(3);
  R := R + [7];
  Insert(8, R, 0);
  WriteLn(Text(R), ' ', SumInts(R));
  WriteLn(Length(CountUp(0)), ' ', SumInts(CountUp(0)));

  // Changed, cut and replaced by the callback
  A := [1, 2, 3, 4];
  R := MapInts(function(X: Integer): Integer
    begin
      if Length(A) > 2 then
      begin
        A[3] := 1000;
        SetLength(A, 2);
      end
      else
        A := [X];
      Result := X * 10;
    end, A);
  WriteLn(Text(R), ' |', Text(A));

  S := ReverseSingles(ReverseSingles([0.5, -0.0, 1.5]));
  WriteLn(S[0]:0:1, ' ', 1 / S[1] < 0, ' ', S[2]:0:1);
  U := ReverseU64(ReverseU64([High(UInt64), 0, 1]));
  WriteLn(U[0], ' ', U[1], ' ', U[2]);
end.
