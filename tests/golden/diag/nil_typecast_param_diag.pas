program NilTypecastParamDiag;

// `nil` converted explicitly to a type parameter that is not constrained to a reference
// (semantics.md 2.5, generics.md 3.3): E0762, the same as assigning `nil` to it.

type
  TBox<T> = class
    function Get: T;
  end;

function TBox<T>.Get: T;
begin
  Result := T(nil);
end;

begin
end.
