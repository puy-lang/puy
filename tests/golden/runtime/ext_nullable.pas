// puy-test: test-ext
// `Option` of value types passed to and returned from an extension as `Nullable<T>`
// (`docs/spec/extensions.md` 7.7): `None` is no value, in parameters, results, methods,
// properties and fields of records.
program ExtNullable;

uses System.SysUtils, TestExt.Nullable;

function Show(const N: Nullable<Integer>): string;
begin
  if N.HasValue then
    Result := IntToStr(N.Value)
  else
    Result := '-';
end;

var
  N: Nullable<Integer>;
  S: Nullable<string>;
  P: Nullable<TPair>;
  B: Nullable<TArray<Byte>>;
  NB: Nullable<Nullable<Boolean>>;
  O, F: TOptions;
  L: TLimit;
  Pair: TPair;
  Bytes: TArray<Byte>;
  Tags: TArray<string>;
  I: Integer;
begin
  WriteLn(Show(NextInt(41)), ' ', Show(NextInt(N)));
  N := 7;
  WriteLn(Show(NextInt(N)));
  N.Clear;
  WriteLn(Show(NextInt(N)));

  WriteLn(Describe(Default(Nullable<Int64>), Default(Nullable<Double>), Default(Nullable<string>),
    Default(Nullable<UTF8String>), Default(Nullable<TArray<Byte>>), Default(Nullable<UCS4Char>),
    Default(Nullable<Boolean>), Default(Nullable<TLevel>), Default(Nullable<TPair>)));
  Bytes := [1, 2];
  Pair.A := 3;
  Pair.B := 'три';
  WriteLn(Describe(High(Int64), 1.5, '日本', UTF8String('é'), Bytes,
    UCS4Char($1F600), False, TLevel.Loud, Pair));

  S := RepeatText('ab', 3);
  WriteLn(S.HasValue, ' ', S.Value);
  S := RepeatText(S, Default(Nullable<Integer>));
  WriteLn(S.HasValue, ' [', S.GetValueOrDefault, ']');

  P := MakePair(5, 'five');
  WriteLn(P.HasValue, ' ', P.Value.A, ' ', P.Value.B);
  P := MakePair(-1, 'none');
  WriteLn(P.HasValue, ' ', P.GetValueOrDefault.A, ' [', P.GetValueOrDefault.B, ']');

  B := BytesOf('hi');
  WriteLn(B.HasValue, ' ', Length(B.Value), ' ', B.Value[0], ' ', B.Value[1]);
  B := BytesOf('');
  WriteLn(B.HasValue, ' ', Length(B.GetValueOrDefault));

  NB := Nested(True, Default(Nullable<Boolean>));
  WriteLn(NB.HasValue, ' ', NB.Value.HasValue);
  NB := Nested(True, True);
  WriteLn(NB.HasValue, ' ', NB.Value.HasValue, ' ', NB.Value.Value);
  NB := Nested(False, True);
  WriteLn(NB.HasValue);

  WriteLn(Show(CheckedHalf(10)), ' ', Show(CheckedHalf(N)));
  try
    CheckedHalf(3);
  except
    on E: EArgumentException do
      WriteLn(E.ClassName, ': ', E.Message);
  end;

  O := EmptyOptions;
  WriteLn(Show(O.Port), ' ', O.Host.HasValue, ' ', O.Ratio.HasValue, ' ', O.Level.HasValue, ' ',
    O.Pair.HasValue, ' ', O.Tags.HasValue, ' ', Length(O.Counts));
  WriteLn(O.Counts[0].HasValue, ' ', O.Counts[1].Value);
  F := Fill(O);
  WriteLn(Show(F.Port), ' ', F.Host.Value, ' ', F.Ratio.HasValue, ' ', Ord(F.Level.Value), ' ',
    F.Pair.HasValue, ' ', F.Tags.HasValue, ' ', F.Counts[0].HasValue, ' ', F.Counts[1].Value);
  O.Port := 8080;
  O.Ratio := 0.25;
  O.Level := TLevel.Loud;
  Pair.A := 1;
  Pair.B := 'one';
  O.Pair := Pair;
  Tags := ['a', 'b'];
  O.Tags := Tags;
  O.Counts := [Default(Nullable<Int64>), 2, 3];
  F := Fill(O);
  WriteLn(Show(F.Port), ' ', F.Host.Value, ' ', F.Ratio.Value:0:2, ' ', Ord(F.Level.Value), ' ',
    F.Pair.Value.A, ' ', F.Pair.Value.B, ' ', Length(F.Tags.Value), ' ', F.Tags.Value[2]);
  for I := 0 to High(F.Counts) do
    if F.Counts[I].HasValue then
      Write(F.Counts[I].Value, ' ')
    else
      Write('- ');
  WriteLn;

  L := TLimit.Create(Default(Nullable<Integer>));
  WriteLn(Show(L.Max), ' ', L.Clamp(100));
  L.Max := 10;
  WriteLn(Show(L.Max), ' ', L.Clamp(100));
  L.Max := Default(Nullable<Integer>);
  WriteLn(Show(L.Max), ' ', L.Clamp(100));
  L := TLimit.Create(5);
  WriteLn(Show(L.Max), ' ', L.Clamp(100));
end.
