program LoggingValuesZeroArray;

// All-zero static arrays have no heap storage. Log their elements as zero-initialized values.
uses
  System.SysUtils, Puy.Logging;

type
  TPoint = record
    X, Y: Integer;
  end;

var
  V: array[0..1] of TValue;
  W: array[0..1] of TInstant;
  I: array[0..1] of Integer;
  S: array[0..1] of string;
  P: array[0..1] of TPoint;
begin
  Log.Info('m', ['v', TValue.From(V), 'w', TValue.From(W),
                 'i', TValue.From(I), 's', TValue.From(S), 'p', TValue.From(P)]);
end.
