// puy-test: no-process, clock=0
program SignalsNoProcess;

// Without Process, Watch succeeds and nothing arrives: a wait is a wait outside the program,
// so it ends at its deadline instead of being reported as a deadlock.
uses
  System.SysUtils, Puy.Signals, Puy.Tasks;

begin
  var W := TSignals.Watch([TSignal.sigInt, TSignal.sigTerm]);
  var S: TSignal;
  WriteLn(W.TryReceive(S), ' ', Ord(S));
  WriteLn(TTask.Select([W.Receiving, TTask.After(10)]));
  try
    TTask.WithTimeout(10,
      procedure
      begin
        W.Receive;
      end);
  except
    on E: Exception do WriteLn(E.ClassName);
  end;
  W.Close;
  WriteLn('done');
end.
