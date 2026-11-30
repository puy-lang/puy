program ReapOrphansEnv;

// PUY_REAP_ORPHANS=1 turns the reaping of orphans on before the program starts.
uses
  Puy.Process;

begin
  WriteLn(TProcesses.ReapOrphans);
  TProcesses.ReapOrphans := False;
  WriteLn(TProcesses.ReapOrphans);
end.
