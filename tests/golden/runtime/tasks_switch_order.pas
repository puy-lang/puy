program TasksSwitchOrder;

// Tasks switch only where they wait (docs/spec/tasks.md 2.1): a started task waits in the queue
// until the caller waits, the queue is first in first out, and TTask.Yield goes to its end.

uses
  Puy.Tasks;

procedure Worker(const Name: string; Steps: Integer);
var
  I: Integer;
begin
  for I := 1 to Steps do
  begin
    WriteLn(Name, ' ', I);
    TTask.Yield;
  end;
end;

begin
  var F := TTask.Future(
    procedure
    begin
      WriteLn('child');
    end);
  WriteLn('main 1');
  TTask.Yield;
  WriteLn('main 2');
  F.Wait;

  // Three tasks take turns at each Yield, in the order they were started
  var A := TTask.Future(procedure begin Worker('a', 3) end);
  var B := TTask.Future(procedure begin Worker('b', 2) end);
  var C := TTask.Future(procedure begin Worker('c', 1) end);
  WriteLn('started');
  A.Wait;
  WriteLn('a done, b done: ', B.IsDone, ', c done: ', C.IsDone);

  // Yield with no other runnable task goes on at once
  TTask.Yield;
  WriteLn('alone');
end.
