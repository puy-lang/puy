program OverloadArrayOfConstNil;

// An open array constructor with `nil` in it does not fit a class parameter,
// so the overload with `array of const` is chosen (semantics.md 4.7).

type
  TA = class
  end;

procedure P(const S: string; const A: array of const); overload;
begin
  WriteLn(S, ' array of const ', Length(A));
end;

procedure P(const S: string; const A: TA); overload;
begin
  WriteLn(S, ' TA');
end;

var
  N: TA;
begin
  N := nil;
  P('x', [1, nil]);
  P('y', [nil]);
  P('z', N);
end.
