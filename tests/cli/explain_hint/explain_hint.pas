program ExplainHint;

function F(N: Integer): Integer;
var
  V: Integer;
begin
  if N > 0 then
    V := 1;
  Result := V;
  with N do
    WriteLn(N);
end;

begin
  WriteLn(F(1));
end.
