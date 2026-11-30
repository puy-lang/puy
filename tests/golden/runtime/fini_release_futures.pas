program FiniReleaseFutures;

// The futures left in a global variable are released after <main> (units.md 5.4): their
// destructors (TTaskCore.Destroy) take more than one slice of the budget, and the finishing
// stage goes on with them in the next slice instead of starting over (which ran the <fini> of
// Puy.Tasks over the destructor's frames). The test suite's slice is 10000 instructions;
// futures of tasks and of a task group alike.

uses
  System.SysUtils, Puy.Tasks;

var
  A: TArray<ITask>;
  B: TArray<IFuture<Integer>>;
  I: Integer;

begin
  SetLength(A, 4000);
  for I := 0 to High(A) do
  begin
    A[I] := TTask.Future(procedure begin end);
    A[I].Wait;
  end;
  WriteLn(Length(A));
  SetLength(B, 4000);
  TTask.Group(
    procedure(G: TTaskGroup)
    var
      J: Integer;
    begin
      for J := 0 to High(B) do
        B[J] := G.Future<Integer>(function: Integer begin Result := 1; end);
    end);
  WriteLn(Length(B));
end.
