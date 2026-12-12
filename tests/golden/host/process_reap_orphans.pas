// puy-test: native-only, test-child
program ProcessReapOrphans;

// Reaping orphans collects every exited child, yet each child started with TCommand still gets
// its own exit status, also when many end at the same time and after turning it off again.
// ReapOrphans is process-wide, so this is the only golden case that may read or change it: cases
// run in parallel in one process.
uses
  System.SysUtils, Puy.Process, Puy.Tasks;

procedure RunMany(const ProgramName: string);
begin
  var Children: TArray<TChildProcess>;
  SetLength(Children, 8);
  for var I := 0 to High(Children) do
    Children[I] := TCommand.Create(ProgramName).Arg('exit=' + IntToStr(I + 10)).Spawn;
  var Codes := '';
  for var I := 0 to High(Children) do
    Codes := Codes + ' ' + IntToStr(Children[I].Wait.Code);
  WriteLn(Codes.Trim);
end;

procedure Check(const ProgramName: string);
begin
  WriteLn(TProcesses.ReapOrphans);
  TProcesses.ReapOrphans := True;
  WriteLn(TProcesses.ReapOrphans);
  RunMany(ProgramName);

  // A child that ends while nobody waits keeps its status for a later TryWait and Wait. The
  // child ends late on purpose. A Sleep between the polls would not hold the stopped clock of
  // the case (nothing waits for I/O) and would run out the time limit within milliseconds, so
  // each poll waits for a short helper child instead, which holds the clock.
  var Child := TCommand.Create(ProgramName).Args(['sleep=100', 'exit=4']).Spawn;
  var Status: TExitStatus;
  var Polls := 0;
  while not Child.TryWait(Status) and (Polls < 500) do
  begin
    TCommand.Create(ProgramName).Arg('sleep=20').Status;
    Inc(Polls);
  end;
  WriteLn(Status.ToString, ' ', Child.Wait.ToString);
  WriteLn(TCommand.Create(ProgramName).Args(['out=hello', 'exit=5']).Output(False).StdoutText.Trim,
    ' ', TCommand.Create(ProgramName).Arg('exit=6').Status.Code);

  TProcesses.ReapOrphans := False;
  WriteLn(TProcesses.ReapOrphans);
  RunMany(ProgramName);
end;

begin
  var ProgramName := GetEnvironmentVariable('PUY_TEST_CHILD');
  try
    // A status taken by the reaping would leave a wait hanging: fail instead.
    TTask.WithTimeout(20000, procedure begin Check(ProgramName); end);
  except
    on E: ETimeoutError do WriteLn('timed out');
  end;
  TProcesses.ReapOrphans := False;
end.
