program SignalsThirdInterrupt;

// After the watcher took the first `run.interrupt()` and the second started the end of the
// program, the third ends it at once, without the grace period (1000 s here), with the report of
// the task left (docs/spec/web.md 4.8).

uses System.SysUtils, Puy.Signals;

begin
  TSignals.ShutdownGrace := 1000000;
  var Watcher := TSignals.Watch([TSignal.sigInt]);
  WriteLn('ready');
  try
    Sleep(1000000);
  finally
    WriteLn('cleaning up');
    Sleep(1000000);
    WriteLn('not reached');
  end;
end.
