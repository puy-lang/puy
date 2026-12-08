program LoggingFieldKeys;

// The fields of a call of Puy.Logging written as an array constructor are read as the unit reads
// them (W0034; docs/spec/stdlib/Puy.Logging/README.md 3.2): an element where a key is expected
// that is neither a string nor a TLogField, and a key without a value, are reported. A string,
// a UTF8String or a TLogField is a key; a TValue stops the check (its type is known only when the
// program runs). Every routine of the unit with such fields is checked; others are not.

uses
  Puy.Logging;

procedure Mine(const Msg: string; const Fields: array of const);
begin
end;

begin
  var V: TValue := 'k';
  var U: UTF8String := 'u';
  Log.Info('ok', ['a', 1, U, 2, LogField('f', 3), LogGroup('g', ['x', 4])]);
  Log.Info('number', ['a', 1, 42, 'b', 2]);
  Log.Warn('dangling', ['a', 1, 'b']);
  Log.Error('nil', [nil, 1]);
  Log.Debug('value', [V, 1, 2, 3]);
  var L := Log.Bind([3.5, 'x']);
  L.Info('bound');
  TLog.WithFields(['id'], procedure begin end);
  var G := LogGroup('g', [True, 'x', 'y']);
  Log.Info('group', [G]);
  Mine('not checked', [1, 2, 3]);
end.
