// The fix for an unused variable among several names removes only that name and its `,`
// (docs/spec/semantics.md 4.6)
program InlineVarListUnused;

procedure First;
begin
  var A, B, C: Integer;
  B := 1;
  C := 2;
  WriteLn(B + C);
end;

procedure Middle;
begin
  var A, B, C: Integer;
  A := 1;
  C := 2;
  WriteLn(A + C);
end;

procedure Last;
begin
  var A, B, C: Integer;
  A := 1;
  B := 2;
  WriteLn(A + B);
end;

// No fix for a variable that is assigned
procedure Assigned;
begin
  var A, B: Integer;
  A := 1;
  B := 2;
  WriteLn(B);
end;

begin
  First;
  Middle;
  Last;
  Assigned;
end.
