// puy-test: native-only, test-child, clock=0
program ClockIoWait;

// The runner does not move the stopped clock to a timer while a wait on real I/O (here a child
// process) is outstanding, in the case's own isolate or in one it started; the isolates share
// the stopped clock, which moves to the earliest of their timers (docs/design/testing.md 3.2).
uses
  System.SysUtils, System.Diagnostics, Puy.Process, Puy.Tasks, Puy.Isolates;

// The exit code of a child that sleeps, then exits, waited for within a deadline far away.
function RunChild(const Code: string): Cardinal;
begin
  var ProgramName := GetEnvironmentVariable('PUY_TEST_CHILD');
  Result := TTask.WithTimeout<Cardinal>(5000,
    function: Cardinal
    begin
      Result := TCommand.Create(ProgramName).Args(['sleep=20', 'exit=' + Code]).Spawn.Wait.Code;
    end);
end;

begin
  var Clock := TStopwatch.StartNew;
  WriteLn('child: ', RunChild('3'), ', clock moved: ', Clock.ElapsedMilliseconds);

  var Sleeper := TIsolate.Run<Int64>(
    function: Int64
    begin
      var Own := TStopwatch.StartNew;
      Sleep(1500);
      Result := Own.ElapsedMilliseconds;
    end);
  WriteLn('isolate slept: ', Sleeper.Value);

  var Waiter := TIsolate.Run<Cardinal>(
    function: Cardinal
    begin
      Result := RunChild('4');
    end);
  WriteLn('child of an isolate: ', Waiter.Value);
end.
