// puy-test: clock=0
program TasksDumpWaits;

// The states of the waits on a channel, a lock and TTask.Select in the dump of the tasks
// (docs/spec/tasks.md 9.3). Only the state lines are printed: the frames are tasks_dump's.

uses
  System.SysUtils, Puy.Tasks, Puy.Isolates, Puy.Runtime;

begin
  var Ch := TChannel<Integer>.Create;
  var M := TMutex.Create;
  var S := TSemaphore.Create(0);
  M.Acquire;
  var A := TTask.Future(procedure begin Ch.Receive end);
  var B := TTask.Future(procedure begin M.Acquire end);
  var C := TTask.Future(procedure begin TTask.Select([Ch.Receiving, TTask.After(1000)]) end);
  var D := TTask.Future(procedure begin S.Acquire end);
  TTask.Yield;
  for var Line in TTaskStats.Dump.Split([sLineBreak]) do
    if Line.StartsWith('task') then
      WriteLn(Line);
  A.Cancel;
  B.Cancel;
  C.Cancel;
  D.Cancel;
  M.Release;
end.
