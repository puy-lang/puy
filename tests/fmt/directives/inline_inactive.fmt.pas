program InlineInactive;
begin
  {$IFDEF FOO}
  A;
  {$ENDIF}
  B;
end.
