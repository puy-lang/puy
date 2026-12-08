program OverloadCtorNilNoMatch;

// No overload takes an open array constructor, so the call is E0735 and the
// `nil` in it gets no diagnostic of its own (semantics.md 4.7).

type
  TA = class
  end;

procedure P(const S: string; X: Integer); overload;
begin
end;

procedure P(const S: string; const A: TA); overload;
begin
end;

begin
  P('x', [1, nil]);
end.
