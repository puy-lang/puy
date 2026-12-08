program CtorMismatchNilElem;

// An array constructor that does not fit its target is one E0702; its `nil`
// element has no type to take, and gets no E0702 of its own (semantics.md 3).

type
  TA = class
  end;

procedure Q(const S: string; const A: TA);
begin
end;

var
  X: TA;

begin
  Q('z', [1, nil]);   // E0702 for the constructor only
  Q('z', [[nil]]);    // nested: E0702 for the outer constructor only
  X := [1, nil];      // E0702 for the constructor only
end.
