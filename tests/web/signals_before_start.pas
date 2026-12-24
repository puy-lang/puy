program SignalsBeforeStart;

// A signal sent while the runtime is loaded comes as the program starts, before it can watch:
// SIGTERM ends it where it first waits (docs/spec/web.md 4.8).

uses System.SysUtils, Puy.Signals;

begin
  var Watcher := TSignals.Watch([TSignal.sigTerm]);
  Watcher.Receive;
  WriteLn('not reached');
end.
