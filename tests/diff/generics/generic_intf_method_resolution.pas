program GenericIntfMethodResolution;

// Method resolution clauses naming an interface with type arguments (objects.md 7.1): a closed
// instantiation (`IFoo<Integer>.Run`) lets a class implement two interfaces with a method of the
// same name, and a generic class names its interface with its own type parameter
// (`IGetter<T>.Get`), which each instantiation of the class follows.

type
  IFoo<T> = interface
    procedure Run(const X: T);
  end;

  IBar = interface
    procedure Run(const X: Integer);
  end;

  TBoth = class(TInterfacedObject, IFoo<Integer>, IBar)
  public
    procedure IFoo<Integer>.Run = FooRun;
    procedure FooRun(const X: Integer);
    procedure Run(const X: Integer);
  end;

  IGetter<T> = interface
    function Get: T;
  end;

  TBox<T> = class(TInterfacedObject, IGetter<T>)
  private
    FValue: T;
  public
    constructor Create(const AValue: T);
    function IGetter<T>.Get = GetValue;
    function GetValue: T;
  end;

procedure TBoth.FooRun(const X: Integer);
begin
  WriteLn('FooRun ', X);
end;

procedure TBoth.Run(const X: Integer);
begin
  WriteLn('Run ', X);
end;

constructor TBox<T>.Create(const AValue: T);
begin
  inherited Create;
  FValue := AValue;
end;

function TBox<T>.GetValue: T;
begin
  Result := FValue;
end;

var
  F: IFoo<Integer>;
  B: IBar;
  GI: IGetter<Integer>;
  GS: IGetter<string>;
begin
  F := TBoth.Create;
  B := TBoth.Create;
  F.Run(1);
  B.Run(2);
  GI := TBox<Integer>.Create(42);
  GS := TBox<string>.Create('hello');
  WriteLn(GI.Get);
  WriteLn(GS.Get);
end.
