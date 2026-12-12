program FmtOffOverBlock;
// A block opened inside the kept range: its inactive branch stays as it is too, as its reading
// cannot lay out the directives of the block on lines of their own (`inactive-branch`)
begin
  // puy-fmt: off
  X:=1;
  {$IFDEF FOO}
  Y:=2;
  {$ENDIF}
  // puy-fmt: on
  Z := 3;
end.
