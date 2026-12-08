program GenericOverloadSameParamsErrors;

// Overloads with the same number of type parameters compare their parameters with the type
// parameters read by their positions (generics.md 2.3; semantics.md 4.7): `F<U>(X: U)` has the
// parameters of `F<T>(X: T)` (E0701), for routines and methods. A body completes only the
// forward declaration with its own number of type parameters: `procedure P;` is not the body of
// `P<T>` (E0701 without `overload`, and `P<T>` has no body: E0723).

function F<T>(X: T): Integer; overload;
begin
  Result := 1;
end;

function F<U>(X: U): Integer; overload;
begin
  Result := 2;
end;

function H<T>(const S: string): Integer; overload;
begin
  Result := 1;
end;

function H<U>(const S: string): string; overload;
begin
  Result := '2';
end;

procedure P<T>; forward;

procedure P;
begin
end;

type
  TC = class
    function G<T>(X: T): Integer; overload;
    function G<U>(X: U): Integer; overload;
  end;

function TC.G<T>(X: T): Integer;
begin
  Result := 1;
end;

begin
end.
