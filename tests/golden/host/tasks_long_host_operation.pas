// puy-test: test-ext, clock=0, long-host-operation=10000, merge-stderr
program TasksLongHostOperation;

// W0029 (docs/spec/tasks.md 5.5, 10.1): a call of the host still waited for after the time
// (here 10 s on the host's monotonic clock) is warned of once, on standard error after standard
// output is written out, with the stack trace of the task where it waits. The runner moves the
// fixed clock on to the time to warn at whenever the isolate waits.

uses
  System.SysUtils, Puy.Tasks, TestExt;

procedure Load;
begin
  WriteLn('got ', WaitPolls(3, 'data/big.bin'));
end;

begin
  WriteLn('start');
  Load;
  // Without a target, in another task
  TTask.Future(
    procedure
    begin
      WriteLn('task got ', WaitPolls(3, ''));
    end).Wait;
  WriteLn('done');
end.
