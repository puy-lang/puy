// puy-test: clock=0
program SignalsCloseWakes;

// Closing a watcher ends the waits on it in other tasks: Receive raises, and a select chooses
// the case, whose value raises.
uses
  System.SysUtils, Puy.Signals, Puy.Tasks;

begin
  var W := TSignals.Watch([TSignal.sigUsr2]);
  var Receiver := TTask.Future<string>(
    function: string
    begin
      try
        W.Receive;
        Result := 'received';
      except
        on E: EInvalidOperation do Result := 'Receive: ' + E.Message;
      end;
    end);
  var Selector := TTask.Future<string>(
    function: string
    begin
      var C := W.Receiving;
      var Chosen := TTask.Select([C, TTask.After(10000)]);
      try
        C.Value;
        Result := 'value';
      except
        on E: EInvalidOperation do Result := 'Select: ' + IntToStr(Chosen) + ' ' + E.Message;
      end;
    end);
  TTask.Select([TTask.After(20)]);
  W.Close;
  WriteLn(Receiver.Value);
  WriteLn(Selector.Value);
end.
