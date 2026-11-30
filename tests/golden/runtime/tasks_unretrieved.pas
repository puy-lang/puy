// puy-test: clock=0
program TasksUnretrieved;

// The exception of a task nobody read warns when the last reference to its future goes (W0030;
// docs/spec/tasks.md 10.2), with where the task was started. Read by Value, Wait or WaitForAll,
// a task canceled, and the children of a group (the group receives them) do not warn.

uses
  System.SysUtils, Puy.Tasks;

procedure Parse(const S: string);
begin
  StrToInt(S);
end;

procedure Start;
begin
  var F := TTask.Future(procedure begin Parse('x') end);
  F.Status;
  TTask.Yield;
  WriteLn('before the warning');
end;

procedure Discard;
begin
  TTask.Future(procedure begin raise EInvalidOperation.Create('discarded') end);
  TTask.Future(procedure begin end);
end;

begin
  Start;
  WriteLn('after the warning');

  var Read := TTask.Future(procedure begin raise EArgumentException.Create('read') end);
  try
    Read.Wait;
  except
    on E: EArgumentException do
      WriteLn('read: ', E.Message);
  end;
  Read := nil;

  var Canceled := TTask.Future(procedure begin Sleep(1000) end);
  Canceled.Cancel;
  TTask.Yield;
  Canceled := nil;

  try
    TTask.Group(procedure(G: TTaskGroup) begin G.Future(procedure begin raise EArgumentException.Create('child') end) end);
  except
    on E: EArgumentException do
      WriteLn('group: ', E.Message);
  end;

  // A future nobody kept goes with the task's own reference, as the task ends
  Discard;
  TTask.Yield;

  // Left to the end of the program: warned as the future goes then
  var Left := TTask.Detached(procedure begin raise EInvalidOperation.Create('left') end);
  TTask.Yield;
  WriteLn('main ends');
end.
