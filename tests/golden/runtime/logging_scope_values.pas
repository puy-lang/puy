program LoggingScopeValues;

// The fields of a scope of TLog.WithFields are the values of the call (docs/spec/stdlib/
// Puy.Logging/README.md 4.3): changing the variables inside the scope does not change them, also
// when the first record of the scope comes after the change or from a task that outlives the
// scope; the elements are read as fields of the call (3.1), with !BADKEY for the others. Puy.Json
// writes the record by the typed conversion (5).

uses
  System.SysUtils, Puy.Tasks, Puy.Json, Puy.Logging;

type
  TPoint = record
    X, Y: Integer;
  end;

begin
  var Id := 'r-1';
  var N := 1;
  var P := Default(TPoint);
  P.X := 1;
  P.Y := 2;
  var Late: IFuture<Integer> := nil;
  TLog.WithFields(['id', Id, 'n', N, 'p', P, LogField('f', Id)],
    procedure
    begin
      Id := 'r-2';
      N := 2;
      P.X := 9;
      Log.Info('changed', ['id', Id, 'n', N]);
      Log.Info('again');
    end);
  TLog.WithFields(['id', Id],
    procedure
    begin
      Id := 'r-3';
      Late := TTask.Detached<Integer>(
        function: Integer
        begin
          TTask.Yield;
          TTask.Yield;
          Log.Info('in a task after the scope');
          Result := 0;
        end);
    end);
  Late.Value;
  {$WARN log-field-key OFF}
  TLog.WithFields([42, 'k'],
    procedure
    begin
      Log.Info('bad keys');
    end);
end.
