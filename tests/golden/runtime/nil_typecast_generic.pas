program NilTypecastGeneric;

// `nil` converted explicitly to a type parameter constrained to a class, and `nil` in parentheses
// (semantics.md 2.5, generics.md 3.3): the result is `nil` of the type written.

type
  TA = class
  end;
  TBox<T: class> = class
    function Get: T;
  end;

function TBox<T>.Get: T;
begin
  Result := T(nil);
end;

var
  B: TBox<TA>;
begin
  WriteLn(Assigned(TA((nil))));
  B := TBox<TA>.Create;
  WriteLn(Assigned(B.Get));
  B.Free;
end.
