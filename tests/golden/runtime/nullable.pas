program NullableValues;

// Nullable<T> of System, seen without a `uses`: the implicit conversion from T, HasValue, Value,
// both GetValueOrDefault, Clear, Default(Nullable<T>), key equality field by field (no value
// equals no value, a cleared value equals Default), and EInvalidOperation from Value without a value.

type
  TPoint = record
    X, Y: Integer;
  end;

procedure Show(const Name: string; const N: Nullable<Integer>);
begin
  if N.HasValue then
    WriteLn(Name, ': ', N.Value)
  else
    WriteLn(Name, ': no value');
end;

// A generic routine writing Nullable<T> with its own type parameter
function Wrap<T>(const AValue: T): Nullable<T>;
begin
  Result := AValue;
end;

function OrElse<T>(const N: Nullable<T>; const ADefault: T): T;
begin
  Result := N.GetValueOrDefault(ADefault);
end;

var
  Port: Nullable<Integer>;
  Name: Nullable<string>;
  Point: Nullable<TPoint>;
  P: TPoint;
begin
  Show('default', Port);
  Port := 8080;
  Show('assigned', Port);
  WriteLn('or default: ', Port.GetValueOrDefault, ' ', Port.GetValueOrDefault(1));
  Port.Clear;
  Show('cleared', Port);
  WriteLn('or default: ', Port.GetValueOrDefault, ' ', Port.GetValueOrDefault(1));
  WriteLn('cleared = Default: ', KeyEquals(Port, Default(Nullable<Integer>)));
  Port := 0;
  WriteLn('0 = Default: ', KeyEquals(Port, Default(Nullable<Integer>)));
  WriteLn('0 = 0: ', KeyEquals(Port, Nullable<Integer>(0)));

  WriteLn('name: ', Name.HasValue, ' [', Name.GetValueOrDefault, ']');
  Name := 'Puy';
  WriteLn('name: ', Name.HasValue, ' [', Name.Value, ']');
  Name.Clear;
  WriteLn('name cleared = Default: ', KeyEquals(Name, Default(Nullable<string>)));
  WriteLn('name: [', Name.GetValueOrDefault('none'), ']');

  P.X := 1;
  P.Y := 2;
  Point := P;
  WriteLn('point: ', Point.Value.X, ',', Point.Value.Y);
  Point := Default(Nullable<TPoint>);
  WriteLn('point: ', Point.HasValue, ' ', Point.GetValueOrDefault.X);

  WriteLn('wrap: ', Wrap<Integer>(7).Value, ' ', Wrap('s').Value);
  WriteLn('or else: ', OrElse<Integer>(Default(Nullable<Integer>), 9), ' ', OrElse<string>('x', 'y'));
  WriteLn('qualified: ', System.Nullable<Integer>(3).Value);

  try
    WriteLn(Port.Value);
    Port.Clear;
    WriteLn(Port.Value);
  except
    on E: EInvalidOperation do
      WriteLn(E.ClassName, ': ', E.Message);
  end;
  try
    WriteLn(Name.Value);
  except
    on E: EInvalidOperation do
      WriteLn(E.ClassName, ': ', E.Message);
  end;
end.
