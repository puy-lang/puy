program SliceConstantBoundsInLoop;

// A slice (types.md 8.7) with constant bounds takes the same elements inside a loop as outside
// one, for every kind of source: the first index of the source, which the operation reads next
// to the bounds, is a constant too.

type
  TFive = array[1..5] of Integer;

procedure Show(const Name: string; const A: array of Integer);
begin
  Write(Name, ':');
  for var I := 0 to High(A) do
    Write(' ', A[I]);
  WriteLn;
end;

procedure InLoop;
begin
  var S := 'abcdef';
  var U: UTF8String := 'abcdef';
  var F: TFive := [100, 200, 300, 400, 500];
  var D: TArray<Integer> := [10, 11, 12, 13];
  for var I := 1 to 2 do
  begin
    WriteLn('string: ', S[2..4], ' ', S[..3], ' ', S[4..]);
    WriteLn('utf8: ', U[2..4]);
    Show('static array', F[2..3]);
    Show('dynamic array', D[1..2]);
  end;
end;

procedure VariableBounds(L, H: Integer);
begin
  var S := 'abcdef';
  for var I := 1 to 1 do
    WriteLn('variables: ', S[L..H], ' ', S[..H], ' ', S[L..]);
end;

begin
  InLoop;
  VariableBounds(2, 4);
end.
