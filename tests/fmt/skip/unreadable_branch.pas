program UnreadableBranch;
// A branch that does not parse when active stays as it is; the other branches are formatted
begin
  {$IFDEF OTHER_COMPILER}
    X := Y + ;
  {$ELSE}
      X :=   Y;
  {$ENDIF}
  {$IFDEF A}
       B  ;
  {$ENDIF}
end.
