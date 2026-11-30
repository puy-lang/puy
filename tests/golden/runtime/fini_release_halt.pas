program FiniReleaseHalt;

// Halt in the destructor of an object a global variable holds, while the finishing stage
// releases it after more than one slice of the budget (units.md 5.4; the test suite's slice is
// 10000 instructions): handled like Halt in a <fini>, the release goes on with the rest of
// the objects (their destructors run) and the exit code is the one Halt was given.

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
  if N = 15000 then
  begin
    WriteLn('halt at ', N);
    Halt(4);
  end;
  if N = Count then
    WriteLn('destroyed ', N);
  inherited;
end;

begin
  SetLength(A, Count);
  for I := 0 to High(A) do
    A[I] := TFoo.Create;
  WriteLn(Length(A));
end.
