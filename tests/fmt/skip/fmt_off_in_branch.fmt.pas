program FmtOffInBranch;
// `off` without `on` inside a branch keeps the rest of the branch only: the range stops before
// the next directive of the block, and what follows the block is formatted
begin
  {$IFDEF FOO}
  // puy-fmt: off
  X:=1;
  {$ELSE}
  Y := 2;
  {$ENDIF}
  Z := 3;
end.
