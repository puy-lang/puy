// puy-test: native-only, test-child
program ProcessByIdWait;

// Waiting for a process by its ID lets other tasks run and meets the deadline of the caller.
uses
  System.SysUtils, Puy.Process, Puy.Tasks;

begin
  var Program_ := GetEnvironmentVariable('PUY_TEST_CHILD');
  var Child := TCommand.Create(Program_).Arg('sleep=60000').Spawn;
  var Process := TProcesses.Open(Child.Pid);
  try
    TTask.WithTimeout(50, procedure begin Process.Wait; end);
    WriteLn('ended');
  except
    on E: ETimeoutError do WriteLn(E.ClassName);
  end;
  WriteLn('running: ', Process.IsRunning);
  var Killer := TTask.Future<Boolean>(
    function: Boolean
    begin
      Sleep(20);
      Process.Kill;
      Result := True;
    end);
  Process.Wait;
  WriteLn('running: ', Process.IsRunning);
  WriteLn(Killer.Value);
  Child.Wait;
end.
