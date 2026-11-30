// puy-test: native-only, test-child
program ProcessTerminate;

// Termination reports the native exit status, and control calls cannot touch a reaped PID.
uses
  System.Classes, System.SysUtils, Puy.Process, Puy.Signals;

begin
  var ProgramName := GetEnvironmentVariable('PUY_TEST_CHILD');
  var Child := TCommand.Create(ProgramName).Args(['out=ready', 'sleep=60000'])
    .Stdout(TStdio.Pipe).Spawn;
  var Reader := TStreamReader.Create(Child.Stdout);
  if Reader.ReadLine <> 'ready' then
    raise Exception.Create('child did not become ready');
  Child.Terminate;
  var Status := Child.Wait;
  var WindowsExit := (Status.Kind = TExitKind.Exited) and (Status.Code = $C000013A);
  WriteLn(WindowsExit or ((Status.Kind = TExitKind.Signaled) and (Status.Signal = TSignal.sigTerm)));
  Child.Terminate;
  Child.Kill;
  try
    Child.SendSignal(TSignal.sigTerm);
    WriteLn(not WindowsExit);
  except
    on E: ENotSupportedException do WriteLn(WindowsExit and
      (E.ClassName = 'ENotSupportedException'));
  end;
end.
