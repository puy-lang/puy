// puy-test: native-only, test-child, clock=0
program ProcessWait;

// Exit status is cached, and timing out one wait leaves the child and later waits usable.
uses
  System.SysUtils, Puy.Process, Puy.Signals, Puy.Tasks;

function RunExit(const ProgramName, Step: string): Cardinal;
begin
  var Child := TCommand.Create(ProgramName).Arg(Step).Spawn;
  Result := Child.Wait.Code;
end;

begin
  var ProgramName := GetEnvironmentVariable('PUY_TEST_CHILD');
  var Child := TCommand.Create(ProgramName).Arg('exit=3').Spawn;
  var Pid := Child.Pid;
  var Status := Child.Wait;
  WriteLn(Status.Kind, ' ', Status.Code, ' ', Status.Success, ' ', Status.ToString);
  WriteLn(Child.Wait.Code = Status.Code, ' ', (Pid > 0) and (Pid = Child.Pid));
  Child := TCommand.Create(ProgramName).Arg('exit=0').Spawn;
  WriteLn(Child.Wait.Success);

  Child := TCommand.Create(ProgramName).Arg('sleep=60000').Spawn;
  WriteLn(Child.TryWait(Status), ' ', Status.Success);
  Child.Kill;
  Status := Child.Wait;
  WriteLn(Status.Success, ' ',
    ((Status.Kind = TExitKind.Signaled) and (Status.Signal = TSignal.sigKill)) or
    ((Status.Kind = TExitKind.Exited) and (Status.Code = 1)));
  WriteLn(Child.TryWait(Status), ' ', Status.Success);
  Child.Kill;

  Child := TCommand.Create(ProgramName).Arg('sleep=60000').Spawn;
  try
    TTask.WithTimeout(50, procedure begin Child.Wait; end);
  except
    on E: ETimeoutError do WriteLn(E.ClassName);
  end;
  WriteLn(Child.TryWait(Status));
  Child.Kill;
  WriteLn(Child.Wait.Success);

  var A := TTask.Future<Cardinal>(function: Cardinal begin Result := RunExit(ProgramName, 'exit=1'); end);
  var B := TTask.Future<Cardinal>(function: Cardinal begin Result := RunExit(ProgramName, 'exit=2'); end);
  var C := TTask.Future<Cardinal>(function: Cardinal begin Result := RunExit(ProgramName, 'exit=3'); end);
  WriteLn(A.Value, ' ', B.Value, ' ', C.Value);
  Child := TCommand.Create(ProgramName).Arg('exit=0').Spawn;
  Child := nil;
  Child := TCommand.Create(ProgramName).Arg('exit=0').Spawn;
  WriteLn(Child.Wait.Success);
end.
