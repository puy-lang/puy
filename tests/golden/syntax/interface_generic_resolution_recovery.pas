program InterfaceGenericResolutionRecovery;

// A method resolution clause with type arguments missing its `=` or the interface method's name
// (grammar.md 3): E0400 / E0405 supply the missing token and the members after it are read.

type
  IFoo<T> = interface
    procedure Run(const X: T);
  end;

  TImpl = class(TInterfacedObject, IFoo<Integer>)
    procedure IFoo<Integer>.Run DoRun;
    procedure IFoo<Integer>. = DoRun;
    procedure DoRun(const X: Integer);
  end;

procedure TImpl.DoRun(const X: Integer);
begin
end;

begin
end.
