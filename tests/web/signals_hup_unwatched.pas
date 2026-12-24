program SignalsHupUnwatched;

// SIGHUP without a watcher ends the program at once: `finally` does not run, and the exit code is
// 129 (docs/spec/web.md 4.8).

uses System.SysUtils, Puy.Signals;

begin
  var Watcher := TSignals.Watch([TSignal.sigTerm]);
  WriteLn('ready');
  try
    Watcher.Receive;
  finally
    WriteLn('not reached');
  end;
end.
