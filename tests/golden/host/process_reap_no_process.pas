// puy-test: no-process
program ProcessReapNoProcess;

// Without process control, ReapOrphans reads False and cannot be changed.
uses
  System.SysUtils, Puy.Process;

begin
  WriteLn(TProcesses.ReapOrphans);
  try
    TProcesses.ReapOrphans := True;
  except
    on E: ENotSupportedException do WriteLn(E.ErrorKind, ': ', E.Message);
  end;
  try
    TProcesses.BecomeSubreaper;
  except
    on E: ENotSupportedException do WriteLn(E.ErrorKind, ': ', E.Message);
  end;
  WriteLn(TProcesses.ReapOrphans);
end.
