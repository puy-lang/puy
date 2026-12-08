program LoggingValues;

// The values of the fields of a record of the log in text (docs/spec/stdlib/Puy.Logging/README.md
// 5): each type's form, the quoting of strings, groups with their keys joined by `.`, the
// elements that are not keys under `!BADKEY`, and an exception with its stack trace. Without
// Puy.Json in the program, a record and an instance are written as the names of their types
// (logging_values_typed has the typed conversion).

uses
  System.SysUtils, Puy.Logging;

type
  TColor = (Red, Green, Blue);
  TColors = set of TColor;
  TPoint = record
    X, Y: Integer;
  end;
  TThing = class
  end;

procedure Fail;
begin
  raise EConvertError.Create('bad id');
end;

var
  Ints: TArray<Integer>;
  Names: array[0..1] of string;
  Values: TArray<TValue>;
  P: TPoint;
  Thing: TThing;
  Big: UInt64;
  S: Single;
  C: Currency;
  U: UTF8String;
  D: TDateTime;
  Colors: TColors;
  Cls: TClass;
  None: TThing;
  Ch: Char;

begin
  Ints := [1, 2, 3];
  Names[0] := 'a b';
  Names[1] := 'c';
  Values := [TValue.From<Integer>(7), TValue.From<string>('x')];
  Big := High(UInt64);
  S := 0.1;
  C := 12.5;
  U := 'utf8';
  Colors := [TColor.Red, TColor.Blue];
  Cls := TThing;
  None := nil;
  Ch := 'z';
  Log.Info('numbers', ['int', -42, 'big', Big, 'double', 3.25, 'single', S, 'currency', C]);
  Log.Info('others', ['bool', True, 'char', Ch, 'enum', TColor.Green, 'set',
    Colors, 'utf8', U, 'nil', nil]);
  Log.Info('strings', ['empty', '', 'space', 'a b', 'eq', 'a=b', 'quote', 'say "hi"', 'line',
    'one' + #10 + 'two']);
  Log.Info('message with' + #10 + 'a newline');
  Log.Info('arrays', ['ints', Ints, 'names', Names, 'values', Values]);
  D := EncodeDate(2026, 11, 1) + EncodeTime(12, 4, 5, 123);
  Log.Info('times', ['datetime', D, 'date', TDate(EncodeDate(2026, 11, 1)), 'time',
    TTime(EncodeTime(12, 4, 5, 0)), 'instant', TInstant.FromUnixMillis(1793502245123)]);
  P.X := 1;
  P.Y := 2;
  Thing := TThing.Create;
  Log.Info('types', ['record', P, 'object', Thing, 'class', Cls, 'none', None]);
  Thing.Free;
  Log.Info('groups', [LogGroup('http', ['method', 'GET', LogGroup('peer', ['port', 80])]),
    LogField('k', 'v')]);
  // The elements are written under `!BADKEY` (W0034 tells at compile time)
  {$WARN log-field-key OFF}
  Log.Info('bad keys', [42, 'x', 'key']);
  // A key of UTF8String, a field after a key, and a key without a value at the end
  Log.Info('more keys', [U, 1, LogField('f', 2), 'k', LogField('g', 3), 'last']);
  try
    Fail;
  except
    on E: Exception do
      Log.Error('failed', ['error', E, 'after', 1]);
  end;
end.
