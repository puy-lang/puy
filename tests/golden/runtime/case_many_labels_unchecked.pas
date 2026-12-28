program CaseManyLabelsUnchecked;

{$R-}

// A selector out of the range of its type (an unchecked cast) matches no label of a `case` with
// many labels (semantics.md 4.10), even if the labels cover every value of the type: the binary
// search does not take the last label for granted.

type
  TOp = (A, B, C, D, E, F, G, H, I, J, K, L, M, N, O, P, Q, R);

function Name(X: TOp): string;
begin
  case X of
    TOp.A: Result := 'A';
    TOp.B: Result := 'B';
    TOp.C: Result := 'C';
    TOp.D: Result := 'D';
    TOp.E: Result := 'E';
    TOp.F: Result := 'F';
    TOp.G: Result := 'G';
    TOp.H: Result := 'H';
    TOp.I: Result := 'I';
    TOp.J: Result := 'J';
    TOp.K: Result := 'K';
    TOp.L: Result := 'L';
    TOp.M: Result := 'M';
    TOp.N: Result := 'N';
    TOp.O: Result := 'O';
    TOp.P: Result := 'P';
    TOp.Q: Result := 'Q';
    TOp.R: Result := 'R';
  else
    Result := '-';
  end;
end;

begin
  for var V in [-1, 0, 1, 16, 17, 18, 200] do
    Write(Name(TOp(V)), ' ');
  WriteLn;
end.
