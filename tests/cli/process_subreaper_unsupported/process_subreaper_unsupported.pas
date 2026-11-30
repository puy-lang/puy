program ProcessSubreaperUnsupported;

// Only Linux can make a process the subreaper of its orphaned descendants.
uses
  System.SysUtils, Puy.Process;

begin
  try
    TProcesses.BecomeSubreaper;
  except
    on E: ENotSupportedException do WriteLn(E.ClassName, ': ', E.Message);
  end;
  WriteLn(TProcesses.ReapOrphans);
end.
