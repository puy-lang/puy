// puy-test: no-process
program ProcessByIdNoProcess;

// Without process control, no process can be opened or signaled by its ID.
uses
  System.SysUtils, Puy.Process, Puy.Signals;

procedure Fails(const Run: TProc);
begin
  try
    Run;
    WriteLn('nothing');
  except
    on E: ENotSupportedException do WriteLn(E.ErrorKind, ': ', E.Message);
  end;
end;

begin
  Fails(procedure begin TProcesses.Open(1); end);
  Fails(procedure begin var P: TProcess; TProcesses.TryOpen(1, P); end);
  Fails(procedure begin TProcesses.SignalGroup(2, TSignal.sigTerm); end);
end.
