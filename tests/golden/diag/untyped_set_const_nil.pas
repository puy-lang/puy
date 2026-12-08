program UntypedSetConstNil;

// A constant `[…]` without a written type whose first element has no type of
// its own gets no diagnostic for the constructor, so its elements, `nil`
// included, are reported (semantics.md 3).

const
  C = [nil];
  D = [nil, 1];
  E = [[nil]];

begin
  WriteLn(Length(C));
end.
