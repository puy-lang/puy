program SignalsKill;

// SIGKILL ends the program at once, even one that never waits and watches every signal it can
// (docs/spec/web.md 4.8).

uses Puy.Signals;

begin
  var Watcher := TSignals.Watch([TSignal.sigInt, TSignal.sigTerm, TSignal.sigHup]);
  WriteLn('ready');
  var I := 0;
  try
    while Watcher <> nil do
      I := (I + 1) mod 1000;
  finally
    WriteLn('not reached');
  end;
end.
