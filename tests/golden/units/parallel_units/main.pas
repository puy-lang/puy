program Main;

// An isolate of the pool of TParallel whose initialization fails (docs/spec/isolates.md 17.4):
// the call that started it raises EIsolateInitError with the unit and the original exception as
// InnerException; the isolate is not used again, and the next call starts another one, which
// fails too.

uses
  System.SysUtils, Puy.Isolates, Broken;

procedure Show;
var
  Options: TParallelOptions;
begin
  Options := Default(TParallelOptions);
  Options.MaxIsolates := 1;
  try
    TParallel.Map<Integer, Boolean>([1, 2],
      function(const X: Integer): Boolean
      begin
        Result := Ready;
      end, Options);
    WriteLn('no exception');
  except
    on E: EIsolateInitError do
    begin
      WriteLn(E.ClassName, ': ', E.Message);
      WriteLn('unit ', E.FailedUnit, ', inner ', E.InnerException.ClassName, ': ',
        E.InnerException.Message);
      WriteLn(E.StackTrace);
    end;
  end;
end;

begin
  WriteLn(Ready);
  Show;
  Show;
end.
