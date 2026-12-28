program LoggingValuesUntyped;

// With Puy.Json in a program that gives a log no record and no instance but exceptions, the
// module has no typed conversion (docs/spec/units.md 6.1), and the values are written as ever: a
// field and a group among the fields, an exception, arrays of simple values. A TLogField where a
// value is expected is written as the name of its type
// (docs/spec/stdlib/Puy.Logging/README.md 5.1).

uses
  System.SysUtils, Puy.Json, Puy.Logging;

var
  Ints: TArray<Integer>;
  Fields: TArray<TLogField>;
begin
  Ints := [1, 2];
  Fields := [LogField('a', 1)];
  Log.Info('fields', [LogField('a', 1), LogGroup('g', ['x', 2])]);
  Log.Info('values', ['text', 'a b', 'ints', Ints, 'group', Fields]);
  Log.Info('error', ['error', EConvertError.Create('bad id')]);
  Log.Info('a field as a value', ['k', LogField('a', 1), 'g', LogGroup('g', ['x', 2])]);
end.
