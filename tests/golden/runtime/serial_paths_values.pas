program SerialPathsValues;

// The two paths of the typed conversion (docs/spec/stdlib/Puy.Serialization/README.md 9) give
// the same writer calls and the same JSON for each row of the table of values (8.1): the code
// the compiler generates (SerialWrite<T>, TJson.Serialize<T>) and the path through RTTI
// (TSerialRtti.Write, TJson.SerializeObject); reading the same text through both gives the
// same values and the same errors.
uses System.SysUtils, System.DateUtils, Puy.Json, Puy.Serialization;

type
  [SerialNaming(TSerialNaming.snSnakeCase)]
  TColor = (DarkRed, LightGreen, Blue);
  [SerialAsOrdinal]
  TLevel = (Low, Mid, High);
  TDigit = 0..9;
  TColors = set of TColor;
  TDigits = set of TDigit;
  TLetters = set of Char;
  TTemperature = type Double;
  TCode = type string;
  TStamp = type TDateTime;

  TInts = class
  public
    B: Byte;
    S: ShortInt;
    W: Word;
    C: Cardinal;
    I: Integer;
    I64: Int64;
    U64: UInt64;
    Digit: TDigit;
  end;

  TReals = class
  public
    Sg: Single;
    D: Double;
    Cy: Currency;
    T: TTemperature;
  end;

  TTexts = class
  public
    Ok: Boolean;
    Ch: Char;
    Str: string;
    U8: UTF8String;
    Code: TCode;
  end;

  TEnums = class
  public
    Color: TColor;
    Level: TLevel;
    [SerialAsOrdinal] Color2: TColor;
    Colors: TColors;
    Digits: TDigits;
    Letters: TLetters;
  end;

  TTimes = class
  public
    When: TDateTime;
    Day: TDate;
    Stamp: TStamp;
    At: TInstant;
    Span: TTimeSpan;
    Data: TBytes;
  end;

  TMaybe = class
  public
    Some: Nullable<Integer>;
    None: Nullable<string>;
    Level: Nullable<TLevel>;
  end;

const
  Shapes = [TSerialShape.ssNested, TSerialShape.ssArray, TSerialShape.ssMap,
    TSerialShape.ssNull, TSerialShape.ssJsonValue];

// Writes V through both paths: the writer calls and the JSON must be the same.
procedure Compare<T: class>(const Name: string; const V: T; ShowCalls: Boolean = False);
begin
  var Generated := TSerialRecorder.Create;
  SerialWrite<T>(Generated, V, Shapes);
  var Rtti := TSerialRecorder.Create;
  TSerialRtti.Write(Rtti, TValue.From<TObject>(V));
  var J1 := TJson.Serialize<T>(V);
  var J2 := TJson.SerializeObject(V);
  if (Generated.ToString = Rtti.ToString) and (J1 = J2) then
    WriteLn(Name, ': same ', J1)
  else
  begin
    WriteLn(Name, ': DIFFERENT');
    Write(Generated.ToString, '--', sLineBreak, Rtti.ToString);
    WriteLn(J1);
    WriteLn(J2);
  end;
  if ShowCalls then
    Write(Rtti.ToString);
end;

function Outcome<T: class, NotRefCounted>(const S: string; C: TClass; FromRtti: Boolean): string;
begin
  try
    var V: T;
    if FromRtti then
      V := TJson.DeserializeObject(S, C) as T
    else
      V := TJson.Deserialize<T>(S);
    Result := TJson.Serialize<T>(V);
    V.Free;
  except
    on E: ESerializationError do
    begin
      Result := E.Message;
      for var X in E.Errors do
        Result := Result + sLineBreak + '  ' + X.ToString;
    end;
  end;
end;

// Reads S through both paths: the values read (written again) or the errors must be the same.
procedure CompareRead<T: class, NotRefCounted>(const Name, S: string; C: TClass);
begin
  var A := Outcome<T>(S, C, False);
  var B := Outcome<T>(S, C, True);
  if A = B then
    WriteLn(Name, ' read: same ', A)
  else
    WriteLn(Name, ' read: DIFFERENT', sLineBreak, A, sLineBreak, B);
end;

begin
  var Ints := TInts.Create;
  Ints.B := 200;
  Ints.S := -5;
  Ints.W := 65535;
  Ints.C := 4000000000;
  Ints.I := -7;
  Ints.I64 := -9000000000;
  Ints.U64 := 18000000000000000000;
  Ints.Digit := 7;
  Compare<TInts>('integers', Ints, True);
  CompareRead<TInts>('integers', TJson.Serialize<TInts>(Ints), TInts);
  CompareRead<TInts>('integers', '{"B": 300, "S": 1.5, "U64": -1, "Digit": 12, "I": "x"}', TInts);
  Ints.Free;

  var Reals := TReals.Create;
  Reals.Sg := 1.5;
  Reals.D := 0.1;
  Reals.Cy := 12.3456;
  Reals.T := -40.25;
  Compare<TReals>('reals', Reals);
  CompareRead<TReals>('reals', TJson.Serialize<TReals>(Reals), TReals);
  CompareRead<TReals>('reals', '{"Sg": 1e40, "Cy": 0.12345, "T": "warm"}', TReals);
  Reals.Free;

  var Texts := TTexts.Create;
  Texts.Ok := True;
  Texts.Ch := 'z';
  Texts.Str := 'hé"llo';
  Texts.U8 := 'ü';
  Texts.Code := 'A-1';
  Compare<TTexts>('texts', Texts);
  CompareRead<TTexts>('texts', TJson.Serialize<TTexts>(Texts), TTexts);
  CompareRead<TTexts>('texts', '{"Ok": 1, "Ch": "ab", "Code": 5}', TTexts);
  Texts.Free;

  var Enums := TEnums.Create;
  Enums.Color := TColor.LightGreen;
  Enums.Level := TLevel.High;
  Enums.Color2 := TColor.Blue;
  Enums.Colors := [TColor.DarkRed, TColor.Blue];
  Enums.Digits := [1, 3];
  Enums.Letters := ['a', 'z'];
  Compare<TEnums>('enumerations and sets', Enums, True);
  CompareRead<TEnums>('enumerations and sets', TJson.Serialize<TEnums>(Enums), TEnums);
  CompareRead<TEnums>('enumerations and sets',
    '{"Color": "Purple", "Level": 7, "Colors": ["blue", "pink"], "Digits": [4, 10]}', TEnums);
  Enums.Free;

  var Times := TTimes.Create;
  Times.When := EncodeDateTime(2026, 11, 1, 12, 4, 5, 123);
  Times.Day := EncodeDate(2026, 1, 2);
  Times.Stamp := EncodeDate(2025, 5, 6);
  Times.At := TInstant.FromUnixSeconds(1700000000);
  Times.Span := TTimeSpan.FromMinutes(90);
  Times.Data := [1, 2, 255];
  Compare<TTimes>('dates and bytes', Times);
  CompareRead<TTimes>('dates and bytes', TJson.Serialize<TTimes>(Times), TTimes);
  CompareRead<TTimes>('dates and bytes',
    '{"When": "x", "Day": "2026-02-30", "At": "2026", "Span": "P1Y", "Data": "%%"}', TTimes);
  Times.Free;

  var Maybe := TMaybe.Create;
  Maybe.Some := 42;
  Compare<TMaybe>('nullables', Maybe);
  Maybe.Level := TLevel.Mid;
  Compare<TMaybe>('nullables', Maybe);
  CompareRead<TMaybe>('nullables', TJson.Serialize<TMaybe>(Maybe), TMaybe);
  CompareRead<TMaybe>('nullables', '{"Some": null, "None": "x", "Level": 9}', TMaybe);
  Maybe.Free;
end.
