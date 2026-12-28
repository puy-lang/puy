program LoggingValuesTypedGeneric;

// The only record a log is given is made a TValue in the body of a generic routine: the module
// has the typed conversion, and the record is written as JSON, also from an array of TValue and
// with a TLogField beside it, which is not (docs/spec/units.md 6.1,
// docs/spec/stdlib/Puy.Logging/README.md 5.1).

uses
  System.SysUtils, Puy.Json, Puy.Logging;

type
  TPoint = record
    X, Y: Integer;
  end;

  TWrap = class
    class function Wrap<T>(const V: T): TValue; static;
  end;

class function TWrap.Wrap<T>(const V: T): TValue;
begin
  Result := TValue.From<T>(V);
end;

var
  P: TPoint;
  Values: TArray<TValue>;
begin
  P.X := 1;
  P.Y := 2;
  Values := [TWrap.Wrap<TPoint>(P), TWrap.Wrap<Integer>(3)];
  Log.Info('wrapped', ['point', Values[0], 'number', Values[1]]);
  Log.Info('a field as a value', ['k', LogField('a', 1)]);
end.
