program FiniReleaseDestructors;

// Every destructor of the objects left in a global variable runs after <main> (units.md 5.4),
// though they take more than one slice of the budget (the test suite's is 10000 instructions):
// the finishing stage goes on in the next slice instead of starting over and ending before
// the rest of them.

type
  IFoo = interface
  end;

  TFoo = class(TInterfacedObject, IFoo)
  public
    destructor Destroy; override;
  end;

const
  Count = 20000;

var
  A: TArray<IFoo>;
  N: Integer;
  I: Integer;

destructor TFoo.Destroy;
begin
  Inc(N);
  if N mod 5000 = 0 then
    WriteLn('destroyed ', N);
  inherited;
end;

begin
  SetLength(A, Count);
  for I := 0 to High(A) do
    A[I] := TFoo.Create;
  WriteLn(Length(A));
end.
