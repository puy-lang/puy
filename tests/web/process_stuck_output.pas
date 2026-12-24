program ProcessStuckOutput;

// The last output waits for a reader that never comes: the run does not end, until a signal ends
// it (docs/spec/web.md 4.8). The program itself has ended, so no watcher takes the signal.

uses Puy.Signals, System.SysUtils;

begin
  var Watcher := TSignals.Watch([TSignal.sigTerm]);
  // Fills the stream; the rest is written at the end
  Write(StringOfChar('x', 300000));
  Write('the end');
  if Watcher = nil then
    WriteLn('unused');
end.
