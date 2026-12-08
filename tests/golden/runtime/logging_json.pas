// puy-test: log-format=json
program LoggingJson;

// The records of the log as JSON Lines (`puy.log/1`; docs/spec/stdlib/Puy.Logging/README.md 5):
// the fixed keys first, the fields in their order, a field named like a fixed key under
// `fields.`, numbers, `null`, arrays, groups as objects, the times as strings, NaN as a string and
// an exception as the object of `puy.exception/1` without `schema`.

uses
  System.SysUtils, System.Math, Puy.Logging;

type
  TColor = (Red, Green, Blue);

procedure Fail;
begin
  raise EConvertError.Create('bad id');
end;

var
  Ints: TArray<Integer>;
  Big: UInt64;

begin
  Ints := [1, 2];
  Big := High(UInt64);
  Log.Info('values', ['int', 1, 'big', Big, 'real', 2.5, 'nan', NaN, 'inf', Infinity, 'bool',
    False, 'enum', TColor.Blue, 'nil', nil, 'ints', Ints, 'text', 'a "b"']);
  Log.Logger('server').Warn('fixed keys', ['msg', 'm', 'level', 'l', 'task', 't', 'x', 1]);
  Log.Info('groups', [LogGroup('http', ['method', 'GET', LogGroup('peer', ['port', 80])])]);
  Log.Info('times', ['date', TDate(EncodeDate(2026, 11, 1)), 'instant',
    TInstant.FromUnixMillis(1793502245123)]);
  Log.Info('twice', ['k', 1, 'k', 2]);
  try
    Fail;
  except
    on E: Exception do
      Log.Error('failed', ['error', E]);
  end;
end.
