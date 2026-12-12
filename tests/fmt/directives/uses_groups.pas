// The directives and the ranges `puy-fmt: off` keeps split `uses` into groups sorted on their
// own; an inactive branch is sorted in the reading that formats it.
unit UsesGroups;

interface

uses
  Zeta, Alpha; // after the last

implementation

uses
  // puy-fmt: off
  Zz,   Bb,
  // puy-fmt: on
  Yy, Aa,
{$IFDEF X}
  Qq, Pp,
{$ELSE}
  Nn, Mm,
{$ENDIF}
  Kk;

end.
