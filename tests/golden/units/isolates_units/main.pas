program Main;

// The result of an isolate after its finalization (docs/spec/isolates.md 12.3): an exception of
// a unit's finalization fails the future, after the entry's exception if there was one (then in
// its Suppressed); an initialization that fails gives EIsolateInitError with the unit, the
// original exception as InnerException, and a stack trace of the boundary and the wait.

uses
  System.SysUtils, Puy.Tasks, Puy.Isolates, Config, Broken;

procedure Show(const T: ITask);
begin
  try
    T.Wait;
    WriteLn('no exception');
  except
    on E: EIsolateInitError do
    begin
      WriteLn(E.ClassName, ': ', E.Message);
      WriteLn('unit ', E.FailedUnit, ', inner ', E.InnerException.ClassName, ': ',
        E.InnerException.Message);
      WriteLn(E.StackTrace);
    end;
    on E: Exception do
      WriteLn(E.ClassName, ': ', E.Message, ', suppressed ', Length(E.Suppressed));
  end;
end;

begin
  Show(TIsolate.Run(procedure begin FailFinalization := True end));
  Show(TIsolate.Run(procedure begin end));
  Show(TIsolate.Run(
    procedure
    begin
      FailFinalization := True;
      raise EArgumentException.Create('entry failed');
    end));
  Show(TIsolate.Run(procedure begin end));
end.
