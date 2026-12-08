program CsvTyped;

// TCsv.ReadAll<T> and WriteAll<T> (docs/spec/stdlib/Puy.Csv/README.md 4): a row is a record or
// a class whose members are matched to the columns by name ([SerialName], [CsvName]), or by
// the order of the members without a header; an empty unquoted field is no value and "" is an
// empty string; missing and unknown columns, [Required], Nullable<T>, and the errors of the
// values, all collected in one ESerializationError.

uses
  System.SysUtils, System.Classes, Puy.Serialization, Puy.Csv;

type
  TColor = (Red, Green, Blue);

  TItem = record
    Id: Integer;
    [SerialName('item name')]
    Name: string;
    [CsvName('price_csv')]
    [JsonName('price_json')]
    Price: Currency;
    Color: TColor;
    InStock: Boolean;
    Weight: Nullable<Double>;
    Note: Nullable<string>;
  end;

  [SerialNaming(TSerialNaming.snSnakeCase)]
  TPerson = class
  public
    FirstName: string;
    Age: Integer;
    [Required]
    Email: string;
    Tags: string;
    constructor Create;
  end;

  [DenyUnknownKeys]
  TStrict = record
    A: Integer;
  end;

  TMoney = record
    Amount: Currency;
    Ratio: Double;
  end;

  TStamp = record
    At: TDateTime;
    Data: TBytes;
    Big: UInt64;
    Ratio: Single;
  end;

constructor TPerson.Create;
begin
  Tags := 'none';
end;

procedure ShowItems(const Items: TArray<TItem>);
begin
  for var I in Items do
  begin
    Write('  ', I.Id, ' [', I.Name, '] ', I.Price, ' ', Ord(I.Color),
      ' ', I.InStock, ' weight=');
    if I.Weight.HasValue then
      Write(FloatToStr(I.Weight.Value))
    else
      Write('none');
    if I.Note.HasValue then
      WriteLn(' note=[', I.Note.Value, ']')
    else
      WriteLn(' note=none');
  end;
end;

procedure ShowError(const E: ESerializationError);
begin
  WriteLn('  ', E.ClassName, ': ', E.Message);
  for var Error in E.Errors do
    WriteLn('    ', Error.ToString);
end;

begin
  WriteLn('records:');
  var Items := TCsv.ReadAll<TItem>(
    'Id,item name,price_csv,Color,InStock,Weight,Note,Extra'#13#10 +
    '1,pen,1.25,Green,true,0.5,"",x'#13#10 +
    '2,"ink, blue",10,Blue,FALSE,,,y'#13#10);
  ShowItems(Items);
  var Text := TCsv.WriteAll<TItem>(Items);
  Write(Text.Replace(#13#10, '\r\n'#10));
  ShowItems(TCsv.ReadAll<TItem>(Text));

  WriteLn('missing columns keep the value:');
  ShowItems(TCsv.ReadAll<TItem>('Id,Color'#10'7,Red'));

  WriteLn('classes:');
  var People := TCsv.ReadAll<TPerson>('first_name,age,email'#10'Ann,30,ann@example.com'#10 +
    'Bob,,bob@example.com');
  for var P in People do
  begin
    WriteLn('  ', P.FirstName, ' ', P.Age, ' ', P.Email, ' ', P.Tags);
    P.Free;
  end;

  WriteLn('no header:');
  var Options := TCsvOptions.Default;
  Options.HasHeader := False;
  ShowItems(TCsv.ReadAll<TItem>('3,cup,2.5,Red,true,1e2,hot', Options));
  Write(TCsv.WriteAll<TItem>(TCsv.ReadAll<TItem>('3,cup,2.5,Red,true,1e2,hot', Options),
    Options).Replace(#13#10, '\r\n'#10));

  WriteLn('naming through the options:');
  Options := TCsvOptions.Default;
  Options.Serial.Naming := TSerialNaming.snCamelCase;
  Options.LineBreak := TCsvLineBreak.clLf;
  Write(TCsv.WriteAll<TStamp>([System.Default(TStamp)], Options));

  WriteLn('other values:');
  var Stamps := TCsv.ReadAll<TStamp>('At,Data,Big,Ratio'#10 +
    '2026-11-01T12:04:05.123,aGk=,18446744073709551615,0.25');
  WriteLn('  ', DateTimeToStr(Stamps[0].At), ' ', TEncoding.UTF8.GetString(Stamps[0].Data), ' ',
    Stamps[0].Big, ' ', FloatToStr(Stamps[0].Ratio));
  Write(TCsv.WriteAll<TStamp>(Stamps).Replace(#13#10, '\r\n'#10));

  WriteLn('errors of the values:');
  try
    TCsv.ReadAll<TItem>('Id,item name,price_csv,Color,InStock,Weight'#10 +
      'x,a,1.23456,Purple,yes,'#10 +
      '99999999999,b,1,Red,true,heavy');
  except
    on E: ESerializationError do
      ShowError(E);
  end;
  try
    TCsv.ReadAll<TPerson>('first_name,age'#10'Ann,1'#10'Bob,""');
  except
    on E: ESerializationError do
      ShowError(E);
  end;
  try
    TCsv.ReadAll<TStrict>('A,B'#10'1,2');
  except
    on E: ESerializationError do
      ShowError(E);
  end;
  try
    TCsv.ReadAll<TStamp>('At,Data'#10'2026-13-01,***');
  except
    on E: ESerializationError do
      ShowError(E);
  end;

  WriteLn('the range of Currency and the form of numbers:');
  var Money := TCsv.ReadAll<TMoney>('Amount,Ratio'#10'922337203685477.5807,0'#10 +
    '-922337203685477.5808,-0.5');
  for var M in Money do
    WriteLn('  ', M.Amount, ' ', FloatToStr(M.Ratio));
  try
    TCsv.ReadAll<TMoney>('Amount,Ratio'#10'922337203685477.5808,007'#10 +
      '-922337203685477.5809,-01.5'#10'922337203685478,0.5');
  except
    on E: ESerializationError do
      ShowError(E);
  end;

  WriteLn('a row with another number of fields:');
  try
    TCsv.ReadAll<TItem>('Id,Color'#10'1,Red'#10'2');
  except
    on E: ECsvParseError do
      WriteLn('  ', E.ClassName, ': ', E.Message);
  end;

  WriteLn('streams:');
  var Out := TBytesStream.Create;
  TCsv.WriteAllStream<TItem>(Items, Out);
  Out.Position := 0;
  ShowItems(TCsv.ReadAllStream<TItem>(Out));

  WriteLn('empty:');
  Write(TCsv.WriteAll<TItem>([]));
  WriteLn('  ', Length(TCsv.ReadAll<TItem>('')));
end.
