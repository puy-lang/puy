program YamlTyped;

// TYaml.Serialize<T> / Deserialize<T>: every kind of member as a YAML value and back
// (date-times as strings, records as mappings), a null member written and read as null, the DOM
// in between, any top-level value, and the integers past Int64.
uses
  System.SysUtils, System.Math, System.Generics.Collections, Puy.Serialization, Puy.Yaml;

type
  TColor = (Red, Green, Blue);
  TColors = set of TColor;

  TAddress = record
    City: string;
    [YamlName('zip-code')]
    Zip: string;
  end;

  TItem = record
    Name: string;
    Qty: Integer;
  end;

  TShape = class;
  TCircle = class;

  [SerialSubtypes(TCircle)]
  TShape = class
  public
    Id: Integer;
  end;

  TCircle = class(TShape)
  public
    Radius: Double;
  end;

  TOwner = class
  public
    Name: string;
  end;

  TConfig = class
  public
    Title: string;
    [SerialName('port')]
    Port: Word;
    Enabled: Boolean;
    Ratio: Double;
    Small: Single;
    Price: Currency;
    Big: UInt64;
    Color: TColor;
    Colors: TColors;
    Tags: TArray<string>;
    Matrix: TArray<TArray<Integer>>;
    Address: TAddress;
    Items: TArray<TItem>;
    Limits: TDictionary<string, Integer>;
    Created: TDateTime;
    Day: TDate;
    At: TTime;
    Stamp: TInstant;
    Data: TBytes;
    Count: Nullable<Integer>;
    Missing: Nullable<Integer>;
    Owner: TOwner;
    Nobody: TOwner;
    Shape: TShape;
    destructor Destroy; override;
  end;

  // Names that YAML would read as something else without their quotes
  TWord = (&On, No, Null);

  TWords = record
    [YamlName('on')] A: TWord;
    [YamlName('<<')] B: TWord;
    [YamlName('a: b')] C: TWord;
    [YamlName('1.10')] D: string;
  end;

  TLimits = record
    Low, High: Int64;
  end;

  TBig = record
    Value: UInt64;
  end;

  TPrice = record
    Value: Currency;
  end;

destructor TConfig.Destroy;
begin
  Limits.Free;
  Owner.Free;
  Nobody.Free;
  Shape.Free;
  inherited;
end;

procedure ShowError(const Action: TProc);
begin
  try
    Action();
    WriteLn('no error');
  except
    on E: ESerializationError do
      for var Error in E.Errors do
        WriteLn(Error.ToString);
  end;
end;

begin
  var C := TConfig.Create;
  C.Title := 'demo';
  C.Port := 8080;
  C.Enabled := True;
  C.Ratio := 0.25;
  C.Small := 0.1;
  C.Price := 12.3456;
  C.Big := 42;
  C.Color := TColor.Blue;
  C.Colors := [TColor.Red, TColor.Blue];
  C.Tags := ['a', 'b'];
  C.Matrix := [[1, 2], [3]];
  C.Address.City := 'Tokyo';
  C.Address.Zip := '100-0001';
  C.Items := [Default(TItem), Default(TItem)];
  C.Items[0].Name := 'bolt';
  C.Items[0].Qty := 10;
  C.Items[1].Name := 'nut';
  C.Limits := TDictionary<string, Integer>.Create;
  C.Limits.Add('max', 5);
  C.Created := EncodeDate(2026, 11, 1) + EncodeTime(12, 4, 5, 123);
  C.Day := EncodeDate(2026, 11, 2);
  C.At := EncodeTime(8, 30, 0, 0);
  C.Stamp := TInstant.FromUnixSeconds(1793500000);
  C.Data := [1, 2, 3];
  C.Count := 7;
  C.Owner := TOwner.Create;
  C.Owner.Name := 'Ann';
  C.Shape := TCircle.Create;
  C.Shape.Id := 1;
  TCircle(C.Shape).Radius := 2.5;
  var Text := TYaml.Serialize<TConfig>(C);
  Write(Text);
  C.Free;

  WriteLn('-- read back');
  var R := TYaml.Deserialize<TConfig>(Text);
  WriteLn(R.Title, ' ', R.Port, ' ', R.Enabled, ' ', FloatToStr(R.Ratio), ' ',
    FloatToStr(R.Small), ' ', R.Price, ' ', R.Big, ' ', Ord(R.Color), ' ',
    TColor.Blue in R.Colors);
  WriteLn(Length(R.Tags), ' ', R.Matrix[0][1], ' ', R.Matrix[1][0], ' ', R.Address.City, ' ',
    R.Address.Zip, ' ', R.Items[0].Name, ' ', R.Items[1].Qty, ' ', R.Limits['max']);
  WriteLn(DateTimeToStr(R.Created), ' ', DateToStr(R.Day), ' ', TimeToStr(R.At), ' ',
    R.Stamp.ToString, ' ', Length(R.Data));
  WriteLn(R.Count.HasValue, ' ', R.Count.Value, ' ', R.Missing.HasValue, ' ', R.Owner.Name, ' ',
    R.Nobody = nil, ' ', R.Shape.ClassName, ' ', FloatToStr(TCircle(R.Shape).Radius));
  R.Free;

  WriteLn('-- the DOM and back');
  var Item := Default(TItem);
  Item.Name := 'x';
  var Value := TYaml.ToYamlValue<TItem>(Item).AsMapping;
  Value['Qty'] := TYamlInteger.Create(9);
  Item := TYaml.FromYamlValue<TItem>(Value);
  WriteLn(Item.Name, ' ', Item.Qty);
  WriteLn(TYaml.FromYamlValue<Nullable<Integer>>(Value['missing']).HasValue);

  WriteLn('-- top-level values');
  WriteLn(TYaml.Serialize<Integer>(1));
  Write(TYaml.Serialize<TArray<string>>(['a', 'true', '2026-12-25']));
  WriteLn(TYaml.Serialize<TOwner>(nil));
  WriteLn(TYaml.Deserialize<string>('hello'), ' ', TYaml.Deserialize<TArray<Integer>>('[1, 2]')[1],
    ' ', TYaml.Deserialize<TOwner>('') = nil);

  WriteLn('-- names and values that look like others');
  var Words := Default(TWords);
  Words.B := TWord.No;
  Words.C := TWord.Null;
  Words.D := 'yes';
  Text := TYaml.Serialize<TWords>(Words);
  Write(Text);
  Words := TYaml.Deserialize<TWords>(Text, TYamlVersion.yv11);
  WriteLn(Ord(Words.A), ' ', Ord(Words.B), ' ', Ord(Words.C), ' ', Words.D);

  WriteLn('-- the bounds of Int64');
  var Limits := Default(TLimits);
  Limits.Low := Low(Int64);
  Limits.High := High(Int64);
  Text := TYaml.Serialize<TLimits>(Limits);
  Write(Text);
  Limits := TYaml.Deserialize<TLimits>(Text);
  WriteLn(Limits.Low = Low(Int64), ' ', Limits.High = High(Int64));

  WriteLn('-- floats');
  WriteLn(TYaml.Serialize<TArray<Double>>([1, 1e300, NaN, -Infinity]).Replace(#10, ' '));
  var Floats := TYaml.Deserialize<TArray<Double>>('[1, .5, .nan, -.inf]');
  WriteLn(FloatToStr(Floats[0]), ' ', FloatToStr(Floats[1]), ' ', IsNan(Floats[2]), ' ',
    IsInfinite(Floats[3]));

  WriteLn('-- big integers');
  var Big := Default(TBig);
  Big.Value := High(UInt64);
  ShowError(procedure begin TYaml.Serialize<TBig>(Big); end);
  var Options := TSerialOptions.Default;
  Options.LargeIntegersAsString := True;
  var BigText := TYaml.Serialize<TBig>(Big, Options);
  Write(BigText);
  WriteLn(TYaml.Deserialize<TBig>(BigText, Options).Value);
  var Price := Default(TPrice);
  Price.Value := StrToCurr('922337203685477.5807');
  ShowError(procedure begin TYaml.Serialize<TPrice>(Price); end);
end.
