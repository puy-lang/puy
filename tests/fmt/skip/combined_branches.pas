program CombinedBranches;
// Two branches read together give a second `uses`: the branch holding the error is read again
// on its own, and both are formatted
{$IFDEF A}
uses   First  ;
{$ENDIF}
{$IFDEF B}
uses   Second  ;
{$ENDIF}
begin
end.
