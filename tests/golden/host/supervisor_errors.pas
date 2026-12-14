// puy-test: native-only, test-child
program SupervisorErrors;

// The checks of Add, of the properties, of Restart, Signal and Kill, and a second Run while one runs.
uses
  System.SysUtils, Puy.Process, Puy.Signals, Puy.Tasks;

procedure Check(const Proc: TProc);
begin
  try
    Proc;
    WriteLn('no error');
  except
    on E: Exception do WriteLn(E.ClassName, ': ', E.Message);
  end;
end;

begin
  var ProgramName := GetEnvironmentVariable('PUY_TEST_CHILD');
  var S := TSupervisor.Create;
  var Command := TCommand.Create(ProgramName).Arg('sleep=60000');
  Check(procedure begin S.Add(TSupervisedChild.Create('', Command)); end);
  Check(procedure begin S.Add(TSupervisedChild.Create('a'#0, Command)); end);
  Check(procedure begin S.Add(TSupervisedChild.Create('a', nil)); end);
  Check(
    procedure
    begin
      var C := TSupervisedChild.Create('a', Command);
      C.StopTimeout := -1;
      S.Add(C);
    end);
  Check(
    procedure
    begin
      var C := TSupervisedChild.Create('a', Command);
      C.StartSeconds := -1;
      S.Add(C);
    end);
  Check(
    procedure
    begin
      var C := TSupervisedChild.Create('a', Command);
      C.Output := TChildOutput.Callback;
      S.Add(C);
    end);
  var C := TSupervisedChild.Create('a', Command);
  C.Output := TChildOutput.Null;
  C.StartSeconds := 0;
  Check(procedure begin S.Add(C); end);
  Check(procedure begin S.Add(C); end);
  Check(procedure begin S.MaxRestarts := -1; end);
  Check(procedure begin S.RestartPeriod := -1; end);
  Check(procedure begin S.BackoffInitial := -1; end);
  Check(procedure begin S.BackoffMax := -1; end);
  Check(procedure begin S.Restart('b'); end);
  Check(procedure begin S.Restart('a'); end);
  Check(procedure begin S.Signal('b', TSignal.sigTerm); end);
  Check(procedure begin S.Signal('a', TSignal.sigTerm); end);
  Check(procedure begin S.Kill('b'); end);
  Check(procedure begin S.Kill('a'); end);
  Check(procedure begin S.Stop; end);
  var Done := TSupervisedChild.Create('done', TCommand.Create(ProgramName).Arg('exit=0'));
  Done.Restart := TRestartPolicy.Never;
  Done.Output := TChildOutput.Null;
  Done.StartSeconds := 0;
  S.Add(Done);

  TTask.WithTimeout(30000,
    procedure
    begin
      var Other := TTask.Future(
        procedure
        begin
          while (S.Status[0].State <> TChildState.Running) or
              (S.Status[1].State <> TChildState.Exited) do
            TTask.Select([TTask.After(5)]);
          Check(procedure begin S.Kill('done'); end);
          Check(procedure begin S.Run; end);
          Check(procedure begin S.Add(TSupervisedChild.Create('b', Command)); end);
          S.Stop;
        end);
      S.Run;
      Other.Wait;
    end);
  WriteLn(Ord(S.Status[0].State) = Ord(TChildState.Stopped));
end.
