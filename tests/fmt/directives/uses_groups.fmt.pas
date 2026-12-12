// The directives and the ranges `puy-fmt: off` keeps split `uses` into groups sorted on their
// own; an inactive branch is sorted in the reading that formats it.
unit UsesGroups;

interface

uses
  Alpha, // after the last
  Zeta;

implementation

uses
  // puy-fmt: off
  Zz,   Bb,
  // puy-fmt: on
  Aa,
  Yy,
  {$IFDEF X}
  Pp,
  Qq,
  {$ELSE}
  Mm,
  Nn,
  {$ENDIF}
  Kk;

end.
