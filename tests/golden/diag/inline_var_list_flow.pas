// Several names in one inline variable declaration: definite assignment, unused variables and
// duplicate names treat each name on its own (docs/spec/semantics.md 4.1, 4.4, 4.6)
program InlineVarListFlow;

procedure Unassigned;
begin
  var A, B: Integer;
  A := 1;
  // No fix: an initial value would be E0409
  WriteLn(A + B);
  // Not told to list every element, for the same reason
  var C, D: array[0..1] of Integer;
  D := C;
  WriteLn(D[0]);
end;

procedure Duplicate;
begin
  var A, B: Integer;
  A := 1;
  B := 2;
  var C, A: Integer;
  C := A + B;
  WriteLn(C);
  var D, D: Integer;
  D := 1;
  WriteLn(D);
end;

procedure LoopVariable;
begin
  // No fix adding `var`: the body declares the same name, not as the first one
  for K := 1 to 2 do
  begin
    var J, K: Integer;
    J := 1;
    K := 2;
    WriteLn(J + K);
  end;
end;

begin
  Unassigned;
  Duplicate;
  LoopVariable;
end.
