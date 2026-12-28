program IndexedCallStatementValues;

// A procedure stored in an array must still receive the argument.
type
  TProc = procedure(N: Integer);

procedure Show(N: Integer);
begin
  WriteLn(N);
end;

var
  P: array of TProc;
begin
  SetLength(P, 1);
  P[0] := Show;
  P[0](5);
end.
