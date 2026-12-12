program ActiveBranchOnDirectiveLine;
// The branch active in the first reading starts on the line of `{$ELSE}`. Another reading,
// with the first branch made active, leaves it out as formatted in the first, so the first
// branch is formatted too
begin
  {$IFDEF FOO}
  X := 1;
  {$ELSE}
  Y := 2;
  {$ENDIF}
end.
