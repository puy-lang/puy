// puy-test: native-only
program ProcessByIdErrors;

// IDs that name no single process are refused, and a missing process is an error of Open only.
uses
  System.SysUtils, Puy.Process, Puy.Signals;

procedure Fails(const Run: TProc);
begin
  try
    Run;
    WriteLn('nothing');
  except
    on E: EInOutError do WriteLn(E.ClassName, ' ', E.ErrorKind, ': ', E.Message);
    on E: Exception do WriteLn(E.ClassName, ': ', E.Message);
  end;
end;

begin
  Fails(procedure begin TProcesses.Open(0); end);
  Fails(procedure begin TProcesses.Open(-1); end);
  Fails(procedure begin TProcesses.Open(4294967296); end);
  Fails(procedure begin var P: TProcess; TProcesses.TryOpen(0, P); end);
  Fails(procedure begin var P: TProcess; TProcesses.TryOpen(-5, 'x', P); end);
  // Above every ID the systems give
  Fails(procedure begin TProcesses.Open(2147483647); end);
  Fails(procedure begin TProcesses.Open(4294967295); end);
  var Process: TProcess;
  WriteLn(TProcesses.TryOpen(2147483647, Process), ' ', Process = nil);
  Fails(procedure begin TProcesses.SignalGroup(0, TSignal.sigTerm); end);
  Fails(procedure begin TProcesses.SignalGroup(1, TSignal.sigTerm); end);
  Fails(procedure begin TProcesses.SignalGroup(-1, 15); end);
end.
