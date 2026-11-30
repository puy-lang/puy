// puy-test: no-process, clock=0
program SupervisorNoProcess;

// Without process control no child can start: Run raises the host's ENotSupportedException
// instead of restarting, and stops the children it started.
uses
  System.SysUtils, Puy.Process;

const
  States: array[TChildState] of string = ('Starting', 'Running', 'Backoff', 'Stopping',
    'Stopped', 'Exited', 'Fatal');

begin
  var S := TSupervisor.Create;
  S.Add(TSupervisedChild.Create('first', TCommand.Create('tool')));
  S.Add(TSupervisedChild.Create('second', TCommand.Create('tool')));
  try
    S.Run;
  except
    on E: ENotSupportedException do WriteLn(E.ClassName, ': ', E.Message);
  end;
  for var Info in S.Status do
    WriteLn(Info.Name, ' ', States[Info.State], ' ', Info.Restarts, ' ', Info.Pid);
end.
