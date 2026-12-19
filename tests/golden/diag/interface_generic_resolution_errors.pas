program InterfaceGenericResolutionErrors;

// Method resolution clauses naming an interface with type arguments (objects.md 7.1): an
// instantiation the class does not implement (E0750), in a non-generic class and in a generic
// class whose interface uses its type parameter; a type with type arguments that is not an
// interface (E0750); a method the instantiation does not have (E0700); a clause in a record
// (E0750), whose interface is spelled as a type's name like the class's. The class methods named
// by the failed clauses do not implement the interface methods, which are then reported (E0749).

type
  IFoo<T> = interface
    procedure Run(const X: T);
  end;

  IGetter<T> = interface
    function Get: T;
  end;

  TGen<T> = class
  end;

  TOne = class(TInterfacedObject, IFoo<Integer>)
  public
    procedure IFoo<string>.Run = DoRun;
    procedure TGen<Integer>.Run = DoRun;
    procedure IFoo<Integer>.Walk = DoRun;
    procedure DoRun(const X: Integer);
  end;

  TBox<T> = class(TInterfacedObject, IGetter<T>)
  public
    function IGetter<Integer>.Get = GetValue;
    function GetValue: T;
  end;

  TRec = record
    procedure IFoo< Integer >.Run = DoRun;
    procedure DoRun(const X: Integer);
  end;

procedure TRec.DoRun(const X: Integer);
begin
end;

procedure TOne.DoRun(const X: Integer);
begin
end;

function TBox<T>.GetValue: T;
begin
  Result := Default(T);
end;

begin
end.
