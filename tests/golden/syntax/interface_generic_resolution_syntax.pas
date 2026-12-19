program InterfaceGenericResolutionSyntax;

// A method resolution clause naming an interface with type arguments (objects.md 7.1,
// grammar.md 3): after `procedure` / `function` and a name, a `<` whose matching `>` is followed
// by `.` starts a `METHOD_RESOLUTION` with a `GENERIC_TYPE_REF`; a generic method's heading
// (`function Make<U>(…)`) is a `METHOD_DECL`. Nested type arguments close with two `>` tokens.

type
  IFoo<T> = interface
    procedure Run(const X: T);
  end;

  TImpl<T> = class(TInterfacedObject, IFoo<T>, IFoo<TArray<T>>)
    procedure IFoo<T>.Run = DoRun;
    procedure IFoo<TArray<T>>.Run = DoRunAll;
    procedure DoRun(const X: T);
    procedure DoRunAll(const X: TArray<T>);
    function Make<U>(const X: U): U;
  end;

procedure TImpl<T>.DoRun(const X: T);
begin
end;

procedure TImpl<T>.DoRunAll(const X: TArray<T>);
begin
end;

function TImpl<T>.Make<U>(const X: U): U;
begin
  Result := X;
end;

begin
end.
