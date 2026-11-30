// puy-test: clock=0
program SignalsWatchErrors;

// Watch rejects an empty set and the signals that cannot be watched; a closed watcher refuses
// every operation; nothing is queued at first, so the non-waiting forms return at once.
uses
  System.SysUtils, Puy.Signals, Puy.Tasks;

procedure Check(Signals: TSignalSet);
begin
  try
    TSignals.Watch(Signals);
    WriteLn('watched');
  except
    on E: EArgumentException do WriteLn(E.ClassName, ': ', E.Message);
  end;
end;

procedure CheckClosed(const Name: string; const Proc: TProc);
begin
  try
    Proc;
    WriteLn(Name, ': no exception');
  except
    on E: EInvalidOperation do WriteLn(Name, ': ', E.ClassName, ': ', E.Message);
  end;
end;

begin
  Check([]);
  Check([TSignal.sigKill]);
  Check([TSignal.sigUsr2, TSignal.sigStop]);
  Check([TSignal.sigSegv]);
  Check([TSignal.sigBus]);
  Check([TSignal.sigFpe]);
  Check([TSignal.sigIll]);
  Check([TSignal.sigTrap]);
  Check([TSignal.sigAbrt]);
  Check([TSignal.sigPipe]);
  Check([TSignal.sigAlrm]);
  Check([TSignal.sigCont]);
  Check([TSignal.sigOther]);

  var W := TSignals.Watch([TSignal.sigUsr2, TSignal.sigWinch]);
  var S: TSignal;
  WriteLn(W.TryReceive(S), ' ', S = TSignal.sigHup);
  var C := W.Receiving;
  WriteLn(TTask.TrySelect([C]));
  try
    C.Value;
  except
    on E: EInvalidOperation do WriteLn(E.ClassName, ': ', E.Message);
  end;
  WriteLn(TTask.Select([C, TTask.After(10)]));

  W.Close;
  W.Close;
  CheckClosed('Receive', procedure begin W.Receive; end);
  CheckClosed('TryReceive', procedure begin W.TryReceive(S); end);
  CheckClosed('Receiving', procedure begin W.Receiving; end);
  // A case made before Close is chosen at once, and its value reports the closing
  WriteLn(TTask.Select([C, TTask.After(10000)]));
  CheckClosed('Value', procedure begin C.Value; end);
end.
