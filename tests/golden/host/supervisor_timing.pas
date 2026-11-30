// puy-test: native-only, test-child
program SupervisorTiming;

// A child is Starting for its first StartSeconds and Running after them, and the wait before
// each restart of a child that keeps failing at once doubles from BackoffInitial. Only lower
// bounds of the times are checked, so a slow machine does not fail them.
uses
  System.SysUtils, System.Diagnostics, Puy.Process, Puy.Tasks;

const
  States: array[TChildState] of string = ('Starting', 'Running', 'Backoff', 'Stopping',
    'Stopped', 'Exited', 'Fatal');

procedure CheckStartSeconds(const ProgramName: string);
begin
  var S := TSupervisor.Create;
  var C := TSupervisedChild.Create('slow', TCommand.Create(ProgramName).Arg('sleep=60000'));
  C.StartSeconds := 300;
  C.Output := TChildOutput.Null;
  S.Add(C);
  var Clock := TStopwatch.Create;
  var Watcher := TTask.Future(
    procedure
    begin
      while S.Status[0].Pid = 0 do
        TTask.Select([TTask.After(1)]);
      Clock.Start;
      WriteLn(States[S.Status[0].State]);
      while S.Status[0].State = TChildState.Starting do
        TTask.Select([TTask.After(5)]);
      WriteLn(States[S.Status[0].State], ' ', Clock.ElapsedMilliseconds >= 250);
      S.Stop;
    end);
  S.Run;
  Watcher.Wait;
end;

procedure CheckBackoff(const ProgramName: string);
begin
  var S := TSupervisor.Create;
  // 4 restarts after waits of 100, 200, 400 and 800 ms (BackoffMax caps none of them)
  S.BackoffInitial := 100;
  S.MaxRestarts := 4;
  var C := TSupervisedChild.Create('crash', TCommand.Create(ProgramName).Arg('exit=1'));
  C.Output := TChildOutput.Null;
  S.Add(C);
  var Clock := TStopwatch.StartNew;
  try
    S.Run;
  except
    on E: ESupervisorError do WriteLn(E.Message);
  end;
  WriteLn(S.Status[0].Restarts, ' ', Clock.ElapsedMilliseconds >= 1500);
end;

begin
  var ProgramName := GetEnvironmentVariable('PUY_TEST_CHILD');
  TTask.WithTimeout(30000,
    procedure
    begin
      CheckStartSeconds(ProgramName);
      CheckBackoff(ProgramName);
    end);
end.
