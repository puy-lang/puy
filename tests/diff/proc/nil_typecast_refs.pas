program NilTypecastRefs;

// `nil` converted explicitly to an anonymous method type (semantics.md 2.5): the result has the
// type written, so it picks an overload by that type and can be assigned. FPC 3.2.2 has no
// anonymous methods; checked with dcc64.

type
  TRefProc = reference to procedure;
  TRefFn = reference to function: Integer;

procedure Show(X: TRefProc); overload;
begin
  WriteLn('TRefProc ', Assigned(X));
end;

procedure Show(X: TRefFn); overload;
begin
  WriteLn('TRefFn ', Assigned(X));
end;

var
  R: TRefProc;
begin
  R := TRefProc(nil);
  WriteLn(Assigned(R));
  Show(TRefProc(nil));
  Show(TRefFn(nil));
end.
