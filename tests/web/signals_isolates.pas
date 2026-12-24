program SignalsIsolates;

// A signal reaches the watchers of every isolate of the run, and is watched while any of them
// watches it (docs/spec/stdlib/Puy.Signals/README.md 2, 3).

uses System.SysUtils, Puy.Isolates, Puy.Signals, Puy.Tasks;

begin
  var Child := TIsolate.Run<string>(
    function: string
    begin
      var Watcher := TSignals.Watch([TSignal.sigTerm]);
      WriteLn('ready');
      if Watcher.Receive = TSignal.sigTerm then
        Result := 'the isolate received SIGTERM'
      else
        Result := 'the isolate received another signal';
    end);
  WriteLn(Child.Value);
end.
