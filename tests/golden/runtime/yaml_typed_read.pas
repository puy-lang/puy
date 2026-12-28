program YamlTypedRead;

// Reading YAML into typed values: null (6.2 of Puy.Serialization), the scalars that do not fit a
// member (a plain number is not a string), the errors of the input, the depth, anchors and merge
// keys, and the words of YAML 1.1.
uses
  System.SysUtils, System.Generics.Collections, Puy.Serialization, Puy.Yaml;

type
  TColor = (Red, Green, Blue);

  TAddress = record
    City: string;
  end;

  TConfig = record
    Port: Word;
    Enabled: Boolean;
    Ratio: Double;
    Price: Currency;
    Big: UInt64;
    Color: TColor;
    Tags: TArray<string>;
    Created: TDateTime;
    Stamp: TInstant;
    Data: TBytes;
    Address: TAddress;
    Version: string;
  end;

  TNulls = record
    Text: string;
    Items: TArray<Integer>;
    Count: Nullable<Integer>;
    Address: TAddress;
  end;

  TService = record
    Image: string;
    Restart: string;
    Debug: Boolean;
  end;

  TNumbers = record
    Int: Int64;
    Small: Single;
    Price: Currency;
  end;

  TNode = class(TRefObject)
  public
    Next: TNode;
  end;

procedure ShowError(const Action: TProc);
begin
  try
    Action();
    WriteLn('no error');
  except
    on E: ESerializationError do
    begin
      for var Error in E.Errors do
        WriteLn(Ord(Error.Kind), ' ', Error.ToString);
      if E.InnerException <> nil then
        WriteLn('  from ', E.InnerException.ClassName);
    end;
  end;
end;

begin
  WriteLn('-- values that do not fit');
  ShowError(procedure begin
    TYaml.Deserialize<TConfig>('Port: x'#10'Enabled: yes'#10'Ratio: r'#10'Price: 0.12345'#10 +
      'Big: -1'#10'Color: Purple'#10'Tags: t'#10'Created: 2026-12-25 10:00:00'#10 +
      'Stamp: 2026-12-25'#10'Data: "!"'#10'Address: [1]'#10'Version: 1.10');
  end);
  ShowError(procedure begin
    TYaml.Deserialize<TConfig>('Port: 70000'#10'Version: true'#10'Address: {City: 1}'#10'Tags: [~, 2]');
  end);

  WriteLn('-- the ranges of numbers');
  ShowError(procedure begin
    TYaml.Deserialize<TNumbers>('Small: 1.0e+39'#10'Price: 922337203685478');
  end);
  ShowError(procedure begin TYaml.Deserialize<TNumbers>('Price: .nan'); end);
  var Quoted := TSerialOptions.Default;
  Quoted.LargeIntegersAsString := True;
  WriteLn(TYaml.Deserialize<TNumbers>('Int: "-9223372036854775808"', Quoted).Int);
  ShowError(procedure begin
    TYaml.Deserialize<TNumbers>('Int: "-9223372036854775809"', Quoted);
  end);

  WriteLn('-- dates');
  var Dates := TYaml.Deserialize<TConfig>('Created: 2026-12-25'#10'Stamp: 2026-12-25T09:00:00+09:00');
  WriteLn(DateTimeToStr(Dates.Created), ' ', Dates.Stamp.ToString);

  WriteLn('-- null');
  ShowError(procedure begin
    TYaml.Deserialize<TNulls>('Text:'#10'Items: null'#10'Count: ~'#10'Address:'#10);
  end);
  ShowError(procedure begin TYaml.Deserialize<TNulls>(''); end);

  WriteLn('-- errors of the input');
  ShowError(procedure begin TYaml.Deserialize<TNulls>('Text: "a'); end);
  ShowError(procedure begin TYaml.Deserialize<TNulls>('Text: a'#10'Text: b'); end);
  ShowError(procedure begin TYaml.Deserialize<Integer>('--- 1'#10'--- 2'); end);
  ShowError(procedure begin
    TYaml.Deserialize<TArray<Integer>>(StringOfChar('[', 513) + StringOfChar(']', 513));
  end);
  var Options := TSerialOptions.Default;
  Options.MaxDepth := 2;
  ShowError(procedure begin TYaml.Deserialize<TNode>('Next: {Next: ~}', Options); end);
  ShowError(procedure begin TYaml.Deserialize<TNode>('Next: {Next: {Next: ~}}', Options); end);

  WriteLn('-- calls out of order');
  ShowError(procedure begin
    var W := TYamlSerialWriter.Create(TSerialOptions.Default);
    W.BeginObject('T');
    W.WriteInt64(1);
  end);
  ShowError(procedure begin
    var W := TYamlSerialWriter.Create(TSerialOptions.Default);
    W.BeginObject('T');
    W.WriteName('a');
    W.EndObject;
  end);
  ShowError(procedure begin
    var W := TYamlSerialWriter.Create(TSerialOptions.Default);
    W.WriteInt64(1);
    W.WriteInt64(2);
  end);
  ShowError(procedure begin
    var R := TYamlSerialReader.Create(TYamlInteger.Create(1), TSerialOptions.Default);
    R.Finish;
  end);
  ShowError(procedure begin
    var R := TYamlSerialReader.Create(TYamlInteger.Create(1), TSerialOptions.Default);
    R.NextElement;
  end);

  WriteLn('-- anchors and merge keys');
  var Services := TYaml.Deserialize<TArray<TService>>(
    '- &base'#10'  Image: nginx:1.10'#10'  Restart: always'#10'- <<: *base'#10'  Restart: "no"'#10);
  WriteLn(Services[1].Image, ' ', Services[1].Restart);

  WriteLn('-- the words of YAML 1.1');
  ShowError(procedure begin TYaml.Deserialize<TService>('Debug: on'); end);
  WriteLn(TYaml.Deserialize<TService>('Debug: on', TYamlVersion.yv11).Debug);
  Options := TSerialOptions.Default;
  Options.Naming := TSerialNaming.snCamelCase;
  WriteLn(TYaml.Deserialize<TService>('debug: yes', Options, TYamlVersion.yv11).Debug);
end.
