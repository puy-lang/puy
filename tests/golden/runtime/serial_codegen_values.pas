program SerialCodegenValues;

// TJson.Serialize<T> / Deserialize<T> write and read each row of the table of values
// (docs/spec/stdlib/Puy.Serialization/README.md 8.1) through the code the compiler generates,
// and the values read back write the same text; the values that do not fit are errors collected
// with their places.
uses System.SysUtils, System.DateUtils, Puy.Json, Puy.Serialization;

type
  [SerialNaming(TSerialNaming.snSnakeCase)]
  TColor = (DarkRed, LightGreen, Blue);
  [SerialAsOrdinal]
  TLevel = (Low, Mid, High);
  TDigit = 0..9;
  TColors = set of TColor;
  TDigits = set of TDigit;

  TValues = record
    B: Byte;
    S: ShortInt;
    C: Cardinal;
    I64: Int64;
    U64: UInt64;
    Sg: Single;
    D: Double;
    Cy: Currency;
    Ok: Boolean;
    Ch: Char;
    Str: string;
    U8: UTF8String;
    Color: TColor;
    Level: TLevel;
    [SerialAsOrdinal] Color2: TColor;
    Digit: TDigit;
    Colors: TColors;
    Digits: TDigits;
    When: TDateTime;
    Day: TDate;
    At: TInstant;
    Span: TTimeSpan;
    Data: TBytes;
    Maybe: Nullable<Integer>;
    Missing: Nullable<string>;
  end;

procedure Show(const E: ESerializationError);
begin
  WriteLn(E.Message);
  for var X in E.Errors do
    WriteLn('  ', X.ToString);
end;

procedure Fails(const S: string);
begin
  try
    TJson.Deserialize<TValues>(S);
    WriteLn('read');
  except
    on E: ESerializationError do Show(E);
  end;
end;

var
  X, Y: TValues;
begin
  X.B := 200;
  X.S := -5;
  X.C := 4000000000;
  X.I64 := -9000000000;
  X.U64 := 18000000000000000000;
  X.Sg := 1.5;
  X.D := 0.1;
  X.Cy := 12.3456;
  X.Ok := True;
  X.Ch := 'z';
  X.Str := 'hé"llo';
  X.U8 := 'ü';
  X.Color := TColor.LightGreen;
  X.Level := TLevel.High;
  X.Color2 := TColor.Blue;
  X.Digit := 7;
  X.Colors := [TColor.DarkRed, TColor.Blue];
  X.Digits := [1, 3];
  X.When := EncodeDateTime(2026, 11, 1, 12, 4, 5, 123);
  X.Day := EncodeDate(2026, 1, 2);
  X.At := TInstant.FromUnixSeconds(1700000000);
  X.Span := TTimeSpan.FromMinutes(90);
  X.Data := [1, 2, 255];
  X.Maybe := 42;
  var S := TJson.Serialize<TValues>(X);
  WriteLn(S);
  Y := TJson.Deserialize<TValues>(S);
  WriteLn(TJson.Serialize<TValues>(Y) = S);

  // A top-level value of each kind
  WriteLn(TJson.Serialize<Integer>(-3), ' ', TJson.Deserialize<Integer>('12'));
  WriteLn(TJson.Serialize<string>('a'), ' ', TJson.Deserialize<string>('"b"'));
  WriteLn(TJson.Serialize<TColor>(TColor.DarkRed), ' ',
    Ord(TJson.Deserialize<TColor>('"blue"')));
  WriteLn(TJson.Serialize<Nullable<Integer>>(Default(Nullable<Integer>)), ' ',
    TJson.Deserialize<Nullable<Integer>>('null').HasValue);

  // The errors of the rows, collected with their places
  Fails('{"B": 300, "S": 1.5, "Ch": "ab", "Color": "Purple", "Level": 7, "Digit": 12}');
  Fails('{"Colors": ["blue", "pink"], "Digits": [4, 10], "When": "x", "Span": "P1Y"}');
  Fails('{"Data": "%%", "At": "2026", "Maybe": "x", "Ok": 1, "Cy": 0.12345}');
  Fails('[1]');
end.
