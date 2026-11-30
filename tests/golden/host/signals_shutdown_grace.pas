program SignalsShutdownGrace;

// TSignals.ShutdownGrace reads the grace period of the end of the program in milliseconds
// (3000 by default) and sets it in the main isolate: a negative value is
// EArgumentOutOfRangeException, and another isolate reads it but cannot set it
// (EInvalidOperation).
uses
  System.SysUtils, Puy.Signals, Puy.Isolates;

begin
  WriteLn(TSignals.ShutdownGrace);
  TSignals.ShutdownGrace := 250;
  WriteLn(TSignals.ShutdownGrace);
  try
    TSignals.ShutdownGrace := -1;
  except
    on E: Exception do
      WriteLn(E.ClassName, ': ', E.Message);
  end;
  WriteLn(TIsolate.Run<string>(
    function: string
    begin
      Result := IntToStr(TSignals.ShutdownGrace);
      try
        TSignals.ShutdownGrace := 10;
      except
        on E: Exception do
          Result := Result + ' ' + E.ClassName + ': ' + E.Message;
      end;
    end).Value);
  // Back to the default, so that the end of the program waits for the isolate as usual
  TSignals.ShutdownGrace := 3000;
  WriteLn(TSignals.ShutdownGrace);
  WriteLn('main ends');
end.
