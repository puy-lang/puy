program TomlDom;

// A DOM built in code is written as TOML: key/value pairs first, tables under headers, arrays
// of tables as [[…]], inline tables in braces; keys quoted when not bare; strings, floats and
// date-times in the forms of TOML. The written text parses back to the same text.
uses System.SysUtils, System.Math, Puy.Toml;

procedure Check(const T: TTomlTable);
begin
  var Text := T.ToToml;
  Write(Text);
  if TToml.Parse(Text).ToToml = Text then
    WriteLn('(parses back)')
  else
    WriteLn('(DIFFERENT)');
end;

begin
  var Doc := TTomlTable.Create;
  var Server := TTomlTable.Create;
  Server['host'] := TTomlString.Create('a"b\c'#9#10#1#$D800'é');
  Server['port'] := TTomlInteger.Create(8080);
  Doc['server'] := Server;
  Doc['name'] := TTomlString.Create('app');
  Doc['quoted key'] := TTomlBoolean.Create(True);
  Doc[''] := TTomlInteger.Create(-1);
  var Floats := TTomlArray.Create;
  var Values: TArray<Double> := [1.0, 0.1, -0.0, 1e300, 1.5e-7, 123456789012345678.0, NaN,
    Infinity, NegInfinity];
  for var F in Values do
    Floats.Add(TTomlFloat.Create(F));
  Doc['floats'] := Floats;
  var Dates := TTomlArray.Create;
  Dates.Add(TTomlDateTime.Create(TTomlDateTimeKind.dkOffsetDateTime, 2026, 11, 1, 9, 30, 5, 0,
    540));
  Dates.Add(TTomlDateTime.Create(TTomlDateTimeKind.dkOffsetDateTime, 2026, 11, 1, 9, 30, 5,
    120000000, -90));
  Dates.Add(TTomlDateTime.FromInstant(TInstant.FromUnixNanos(1500), 0));
  Dates.Add(TTomlDateTime.FromInstant(TInstant.FromUnixSeconds(0), 9 * 60));
  Dates.Add(TTomlDateTime.FromInstant(TInstant.FromUnixSeconds(0), -1));
  Dates.Add(TTomlDateTime.FromDateTime(EncodeDate(2026, 2, 3) + EncodeTime(4, 5, 6, 7)));
  Dates.Add(TTomlDateTime.FromDateTime(EncodeDate(2026, 2, 3), TTomlDateTimeKind.dkLocalDate));
  Dates.Add(TTomlDateTime.FromDateTime(EncodeTime(4, 5, 6, 0), TTomlDateTimeKind.dkLocalTime));
  Dates.Add(TTomlDateTime.Create(TTomlDateTimeKind.dkLocalTime, 0, 0, 0, 23, 59, 59, 999999999));
  Doc['dates'] := Dates;
  var Point := TTomlTable.Create;
  Point.IsInline := True;
  Point['x'] := TTomlInteger.Create(1);
  var Nested := TTomlTable.Create;
  Nested['y'] := TTomlInteger.Create(2);
  Point['n'] := Nested;
  Doc['point'] := Point;
  // An empty table, a table with only tables in it, an array of tables, a mixed array
  Doc['empty'] := TTomlTable.Create;
  var Outer := TTomlTable.Create;
  var Inner := TTomlTable.Create;
  Inner['k'] := TTomlString.Create('v');
  Outer['inner'] := Inner;
  Doc['outer'] := Outer;
  var Products := TTomlArray.Create;
  for var I := 1 to 2 do
  begin
    var P := TTomlTable.Create;
    P['id'] := TTomlInteger.Create(I);
    var Dims := TTomlTable.Create;
    Dims['w'] := TTomlFloat.Create(I / 2);
    P['dims'] := Dims;
    Products.Add(P);
  end;
  Doc['products'] := Products;
  var Mixed := TTomlArray.Create;
  Mixed.Add(TTomlInteger.Create(1));
  Mixed.Add(Nested);
  Mixed.Add(TTomlArray.Create);
  Doc['mixed'] := Mixed;
  Check(Doc);

  WriteLn('-- values');
  WriteLn(TTomlString.Create('x').ToToml, ' ', Floats.ToToml, ' ', Point.ToString);
  WriteLn(Dates[2].AsInstant.ToUnixNanos, ' ', Dates[3].AsInstant.ToString);

  WriteLn('-- editing');
  var T := TTomlTable.Create;
  for var I := 1 to 12 do
    T['k' + IntToStr(I)] := TTomlInteger.Create(I);
  T['k3'] := TTomlString.Create('replaced');
  WriteLn(T.Count, ' ', T['k3'].AsString, ' ', T['k12'].AsInt64, ' ', T.Keys[2]);
  WriteLn(T.Remove('k1'), ' ', T.Remove('k1'), ' ', T.Count, ' ', T.Keys[0], ' ',
    T['k12'].AsInt64, ' ', T.ContainsKey('k1'));
  WriteLn(T.Pairs[0].Key, '=', T.Pairs[0].Value.ToToml);
  var A := TTomlArray.Create;
  A.Add(TTomlInteger.Create(1));
  A.Add(TTomlInteger.Create(3));
  A.Insert(1, TTomlInteger.Create(2));
  A.Insert(0, TTomlInteger.Create(0));
  A.Delete(3);
  A[0] := TTomlString.Create('zero');
  WriteLn(A.ToToml, ' ', A.Count);

  WriteLn('-- argument errors');
  for var Probe := 0 to 7 do
    try
      case Probe of
        0: A.Add(nil);
        1: T['x'] := nil;
        2: A[5].ToToml;
        3: WriteLn(T.Keys[-1]);
        4: TTomlDateTime.Create(TTomlDateTimeKind.dkLocalDate, 2023, 2, 29, 0, 0, 0);
        5: TTomlDateTime.Create(TTomlDateTimeKind.dkLocalTime, 0, 0, 0, 24, 0, 0);
        6: TTomlDateTime.Create(TTomlDateTimeKind.dkOffsetDateTime, 2026, 1, 1, 0, 0, 0, 0,
          1440);
        7: TTomlDateTime.FromDateTime(0, TTomlDateTimeKind.dkOffsetDateTime);
      end;
    except
      on E: Exception do
        WriteLn(E.ClassName, ': ', E.Message);
    end;
  try
    TTomlDateTime.Create(TTomlDateTimeKind.dkOffsetDateTime, 2300, 1, 1, 0, 0, 0).AsInstant;
  except
    on E: ETomlError do
      WriteLn(E.ClassName, ': ', E.Message);
  end;
end.
