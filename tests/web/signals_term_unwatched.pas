program SignalsTermUnwatched;

// SIGTERM without a watcher (the program closed the one it had) ends the program as SIGINT does,
// with the exit code 143; SIGCHLD and SIGWINCH without one do nothing (docs/spec/web.md 4.8).

uses System.SysUtils, Puy.Signals;

begin
  TSignals.Watch([TSignal.sigTerm]).Close;
  WriteLn('ready');
  try
    Sleep(100);
    WriteLn('still running');
    Sleep(1000000);
    WriteLn('not reached');
  finally
    WriteLn('cleaned up');
  end;
end.
