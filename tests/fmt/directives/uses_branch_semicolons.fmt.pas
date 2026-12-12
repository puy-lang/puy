// A `uses` whose branches each end with `;` is sorted in each branch, in the reading that
// formats it.
program UsesBranchSemicolons;

uses
  {$IFDEF X}
  A,
  B;
  {$ELSE}
  C,
  D;
{$ENDIF}

begin
end.
