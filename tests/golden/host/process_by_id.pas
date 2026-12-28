// puy-test: native-only, test-child
program ProcessById;

// A process is found by its ID, stays the same process for its object, and can be stopped and
// waited for without being the one that started it.
uses
  System.SysUtils, Puy.OS, Puy.Process;

begin
  var Command := TCommand.Create(GetEnvironmentVariable('PUY_TEST_CHILD')).Arg('sleep=60000');
  var Child := Command.Spawn;
  var Process := TProcesses.Open(Child.Pid);
  var Own := TProcesses.Open(Process.ParentPid);
  WriteLn(Process.Pid = Child.Pid);
  WriteLn('running: ', Process.IsRunning);
  WriteLn('own child: ', Own.Pid <> Process.Pid, ' ', Own.StartTime <= Process.StartTime);
  WriteLn('name: ', ChangeFileExt(Process.Name, ''));
  // The clock of the case stands still in the past; the start is on the clock of the OS
  WriteLn('start: ', Process.StartTime > Now);

  // The start ID in a file tells whether the ID still is the same process
  var Same: TProcess;
  WriteLn('same: ', TProcesses.TryOpen(Child.Pid, Process.StartId, Same), ' ', Same <> nil);
  WriteLn('another: ', TProcesses.TryOpen(Child.Pid, 'x' + Process.StartId, Same), ' ', Same = nil);
  WriteLn('empty: ', TProcesses.TryOpen(Child.Pid, '', Same), ' ', Same = nil);

  Process.Kill;
  Process.Wait;
  WriteLn('success: ', Child.Wait.Success);
  WriteLn('running: ', Process.IsRunning);
  // The object keeps what does not change, and has nobody left to stop
  WriteLn(Process.Pid = Child.Pid, ' ', Process.StartId <> '');
  Process.Kill;
  Process.Wait;
  try
    WriteLn(Process.ParentPid);
  except
    on E: EInOutError do
      WriteLn(E.ErrorKind, ': ', E.Message = Format('cannot read process %d: the process has ended',
        [Child.Pid]));
  end;
  try
    WriteLn(Process.Name);
  except
    on E: EInOutError do
      WriteLn(E.ErrorKind);
  end;
end.
