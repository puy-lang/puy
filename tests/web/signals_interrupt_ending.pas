program SignalsInterruptEnding;

// `run.interrupt()` while SIGTERM ends the program ends it at once, without the grace period
// (1000 s here), though the program watches SIGINT: nobody reads the watcher any more
// (docs/spec/web.md 4.8).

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
