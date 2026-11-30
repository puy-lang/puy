// puy-test: native-only, test-child, clock=0
program ProcessExited;

// The exit future is cached, can be selected, and survives a caller's deadline.
uses
  System.SysUtils, Puy.Process, Puy.Tasks;

begin
  var ProgramName := GetEnvironmentVariable('PUY_TEST_CHILD');
  var A := TCommand.Create(ProgramName).Arg('exit=4').Spawn;
  var First := A.Exited;
  WriteLn(First.Value.Code);
  WriteLn(First = A.Exited);

  var Sleeper := TCommand.Create(ProgramName).Arg('sleep=60000');
  A := Sleeper.Spawn;
  var B := TCommand.Create(ProgramName).Arg('exit=0').Spawn;
  WriteLn(TTask.WaitForAny([A.Exited, B.Exited]));
  A.Kill;
  A.Wait;

  A := Sleeper.Spawn;
  First := A.Exited;
  First.Cancel;
  // Cancel requests cancellation. Wait for the future to reach its terminal status.
  try
    First.Wait;
  except
    on E: ECanceledError do begin end;
  end;
  var Replacement := A.Exited;
  WriteLn((First.Status = TTaskStatus.Canceled) and (First <> Replacement));
  A.Kill;
  WriteLn(Replacement.Value.Success);

  var C := Sleeper.Spawn;
  try
    TTask.WithTimeout(50,
      procedure
      begin
        TTask.Select([C.Exited, TTask.After(10000)]);
        WriteLn(False);
      end);
  except
    on E: ETimeoutError do WriteLn(True);
  end;
  C.Kill;
  WriteLn(C.Exited.Value.Success);
end.
