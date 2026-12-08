program TomlTyped;

// TToml.Serialize<T> / Deserialize<T>: members as TOML values (date-times as TOML date-times,
// records under headers, arrays of records as [[…]]); a null member is left out and read back
// as missing; null elsewhere, a top-level value that is not a table and UInt64 past Int64 are
// errors; reading collects the errors of every member.
uses
  System.SysUtils, System.Generics.Collections, Puy.Serialization, Puy.Toml;

type
  TColor = (Red, Green, Blue);
  TColors = set of TColor;

  TAddress = record
    City: string;
    [TomlName('zip-code')]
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

  TWithNullArray = record
    Values: TArray<Nullable<Integer>>;
  end;

  TBig = record
    Value: UInt64;
  end;

  TTimes = record
    A: TDateTime;
    B: TDateTime;
    C: TDateTime;
    D: TInstant;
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
  var Text := TToml.Serialize<TConfig>(C);
  Write(Text);
  C.Free;

  WriteLn('-- read back');
  var R := TToml.Deserialize<TConfig>(Text);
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

  WriteLn('-- dates read as local and offset date-times');
  var Times := TToml.Deserialize<TTimes>('A = 2026-11-01'#10'B = 07:30:00'#10 +
    'C = 2026-11-01T07:30:00.5'#10'D = 2026-11-01T09:00:00+09:00');
  WriteLn(DateTimeToStr(Times.A), ' ', TimeToStr(Times.B), ' ', DateTimeToStr(Times.C), ' ',
    Times.D.ToString);

  WriteLn('-- table and back');
  var Item := Default(TItem);
  Item.Name := 'x';
  var Table := TToml.ToTable<TItem>(Item);
  Table['Qty'] := TTomlInteger.Create(9);
  Item := TToml.FromTable<TItem>(Table);
  WriteLn(Item.Name, ' ', Item.Qty);

  WriteLn('-- big integers');
  var Big := Default(TBig);
  Big.Value := High(UInt64);
  ShowError(procedure begin TToml.Serialize<TBig>(Big); end);
  var Options := TSerialOptions.Default;
  Options.LargeIntegersAsString := True;
  var BigText := TToml.Serialize<TBig>(Big, Options);
  Write(BigText);
  WriteLn(TToml.Deserialize<TBig>(BigText, Options).Value);

  WriteLn('-- write errors');
  var WithNull := Default(TWithNullArray);
  WithNull.Values := [1, Default(Nullable<Integer>)];
  ShowError(procedure begin TToml.Serialize<TWithNullArray>(WithNull); end);
  ShowError(procedure begin TToml.Serialize<Integer>(1); end);
  ShowError(procedure begin TToml.Serialize<TOwner>(nil); end);

  WriteLn('-- read errors');
  ShowError(procedure begin
    TToml.Deserialize<TConfig>('port = "x"'#10'Enabled = 1'#10'Ratio = "r"'#10 +
      'Price = 0.12345'#10'Big = -1'#10'Color = "Purple"'#10'Tags = "t"'#10 +
      'Created = 2026-11-01T00:00:00Z'#10'Stamp = 2026-11-01'#10'Data = "!"'#10 +
      '[Address]'#10'City = 1').Free;
  end);
  ShowError(procedure begin TToml.Deserialize<TConfig>('Title = '#10).Free; end);
  ShowError(procedure begin TToml.Deserialize<TConfig>('[[a]]'#10'[a]').Free; end);
  ShowError(procedure begin TToml.Deserialize<Integer>('a = 1'); end);
end.
