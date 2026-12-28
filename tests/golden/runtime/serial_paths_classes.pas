program SerialPathsClasses;

// The two paths of the typed conversion (docs/spec/stdlib/Puy.Serialization/README.md 9) follow
// the same rules for classes: the members' order with the ancestors first, the properties read
// and written through fields or methods, the attributes and options (4.1–4.6), [SerialSubtypes]
// (8.3) and the instances a member already holds read into (8.4).
uses System.SysUtils, Puy.Json, Puy.Serialization;

type
  TCircle = class;
  TSquare = class;

  [SerialSubtypes(TCircle, TSquare)]
  [SerialTypeKey('kind')]
  TShape = class abstract(TRefObject)
  public
    Name: string;
  end;

  [SerialTypeName('circle')]
  TCircle = class(TShape)
  public
    Radius: Double;
  end;

  TSquare = class(TShape)
  public
    Side: Integer;
  end;

  TBase = class
  public
    Id: Integer;
  end;

  [SerialNaming(TSerialNaming.snCamelCase)]
  TPerson = class(TBase)
  private
    FAge: Integer;
    FNick: string;
    FSecret: string;
    function GetAge: Integer;
    procedure SetAge(Value: Integer);
    function GetUpper: string;
  public
    FullName: string;
    [SerialName('e-mail')] Email: string;
    [JsonName('phone_json')] [TomlName('phone_toml')] [YamlName('phone_yaml')]
    Phone: string;
    [SerialIgnore] Cache: string;
    [Required] Country: string;
    [SerialOmitDefault] Note: string;
    property Age: Integer read GetAge write SetAge;
    property Nick: string read FNick write FNick;
    property Upper: string read GetUpper;
    property Secret: string write FSecret;
  end;

  [DenyUnknownKeys]
  [SerialOmitDefault]
  TStrict = class
  public
    A: Integer;
    B: string;
  end;

  // A record property written by its method, a record with its own key equality (equal when
  // the Major parts are) and a zero of either sign: what [SerialOmitDefault] compares
  TCounter = record
  private
    FCount: Integer;
    procedure SetCount(Value: Integer);
  public
    property Count: Integer read FCount write SetCount;
  end;

  TVersion = record
    Major, Minor: Integer;
    class operator Equal(const A, B: TVersion): Boolean;
    function GetHashCode: Int64;
  end;

  TZero = record
    Value: Double;
  end;

  TRecords = class
  public
    Counter: TCounter;
    [SerialOmitDefault] Version: TVersion;
    [SerialOmitDefault] Zero: TZero;
    [SerialOmitDefault] Zeros: array[0..1] of Double;
  end;

  TOptions = class
  public
    Level: Integer;
    Tag: string;
    constructor Create;
  end;

  TConfig = class
  public
    Options: TOptions;
    Shapes: TArray<TShape>;
    Main: TShape;
    constructor Create;
    destructor Destroy; override;
  end;

function TPerson.GetAge: Integer;
begin
  Result := FAge;
end;

procedure TPerson.SetAge(Value: Integer);
begin
  FAge := Value;
end;

function TPerson.GetUpper: string;
begin
  Result := UpperCase(FullName);
end;

procedure TCounter.SetCount(Value: Integer);
begin
  FCount := Value;
end;

class operator TVersion.Equal(const A, B: TVersion): Boolean;
begin
  Result := A.Major = B.Major;
end;

function TVersion.GetHashCode: Int64;
begin
  Result := Major;
end;

constructor TOptions.Create;
begin
  Level := 1;
  Tag := 'default';
end;

constructor TConfig.Create;
begin
  Options := TOptions.Create;
end;

destructor TConfig.Destroy;
begin
  Options.Free;
  inherited;
end;

const
  Shapes = [TSerialShape.ssNested, TSerialShape.ssArray, TSerialShape.ssMap,
    TSerialShape.ssNull, TSerialShape.ssJsonValue];

procedure Compare<T: class>(const Name: string; const V: T; const Options: TSerialOptions;
  ShowCalls: Boolean = False);
begin
  var Generated := TSerialRecorder.Create(Options, TSerialFormat.sfJson);
  SerialWrite<T>(Generated, V, Shapes);
  var Rtti := TSerialRecorder.Create(Options, TSerialFormat.sfJson);
  TSerialRtti.Write(Rtti, TValue.From<TObject>(V));
  var J1 := TJson.Serialize<T>(V, Options);
  var J2 := TJson.SerializeObject(V, Options);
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

// The calls of both paths with a recorder of another format (its own name attribute).
procedure CompareFormat<T: class>(const Name: string; const V: T; Format: TSerialFormat);
begin
  var Generated := TSerialRecorder.Create(TSerialOptions.Default, Format);
  SerialWrite<T>(Generated, V, Shapes);
  var Rtti := TSerialRecorder.Create(TSerialOptions.Default, Format);
  TSerialRtti.Write(Rtti, TValue.From<TObject>(V));
  WriteLn(Name, ': ', Generated.ToString = Rtti.ToString);
end;

function Outcome<T: class, NotRefCounted>(const S: string; C: TClass; FromRtti: Boolean;
  const Options: TSerialOptions): string;
begin
  try
    var V: T;
    if FromRtti then
      V := TJson.DeserializeObject(S, C, Options) as T
    else
      V := TJson.Deserialize<T>(S, Options);
    Result := TJson.Serialize<T>(V, Options);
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

procedure CompareRead<T: class, NotRefCounted>(const Name, S: string; C: TClass;
  const Options: TSerialOptions);
begin
  var A := Outcome<T>(S, C, False, Options);
  var B := Outcome<T>(S, C, True, Options);
  if A = B then
    WriteLn(Name, ' read: same ', A)
  else
    WriteLn(Name, ' read: DIFFERENT', sLineBreak, A, sLineBreak, B);
end;

begin
  var Defaults := TSerialOptions.Default;
  var P := TPerson.Create;
  P.Id := 7;
  P.FullName := 'Ann Lee';
  P.Email := 'a@example.com';
  P.Phone := '123';
  P.Cache := 'x';
  P.Country := 'JP';
  P.Age := 30;
  P.Nick := 'an';
  Compare<TPerson>('members', P, Defaults, True);
  CompareFormat<TPerson>('members in TOML', P, TSerialFormat.sfToml);
  CompareFormat<TPerson>('members in CSV', P, TSerialFormat.sfCsv);
  CompareFormat<TPerson>('members in YAML', P, TSerialFormat.sfYaml);
  P.Note := 'n';
  var Omit := Defaults;
  Omit.OmitDefaults := True;
  P.Nick := '';
  Compare<TPerson>('omitted defaults', P, Omit);
  CompareRead<TPerson>('members', TJson.Serialize<TPerson>(P), TPerson, Defaults);
  CompareRead<TPerson>('members',
    '{"id": 1, "e-mail": "e", "upper": "skipped", "secret": "s", "cache": "c", "other": 1}',
    TPerson, Defaults);
  var Deny := Defaults;
  Deny.UnknownKeys := TSerialUnknownKeys.ukError;
  CompareRead<TPerson>('unknown keys', '{"id": 1, "country": "x", "other": 1}', TPerson, Deny);
  var Loose := Defaults;
  Loose.CaseInsensitiveKeys := True;
  CompareRead<TPerson>('keys of any case', '{"ID": 2, "COUNTRY": "y", "AGE": 3}', TPerson,
    Loose);
  P.Free;

  var S := TStrict.Create;
  Compare<TStrict>('a type omitting defaults', S, Defaults);
  S.A := 1;
  Compare<TStrict>('a type omitting defaults', S, Defaults);
  CompareRead<TStrict>('a type denying unknown keys', '{"A": 2, "C": 3}', TStrict, Defaults);
  S.Free;

  var Records := TRecords.Create;
  Records.Counter.Count := 3;
  Records.Version.Minor := 2;
  Records.Zero.Value := -0.0;
  Records.Zeros[1] := -0.0;
  Compare<TRecords>('records omitted by their key equality', Records, Defaults);
  Records.Version.Major := 1;
  Compare<TRecords>('records omitted by their key equality', Records, Defaults);
  CompareRead<TRecords>('a record property written by its method',
    '{"Counter": {"Count": 9}, "Version": {"Major": 2, "Minor": 5}}', TRecords, Defaults);
  Records.Free;

  var Snake := Defaults;
  Snake.Naming := TSerialNaming.snSnakeCase;
  var O := TOptions.Create;
  O.Level := 5;
  Compare<TOptions>('naming of the options', O, Snake);
  CompareRead<TOptions>('naming of the options', '{"level": 9, "Tag": "kept"}', TOptions,
    Snake);
  O.Free;

  var Config := TConfig.Create;
  var Circle := TCircle.Create;
  Circle.Name := 'c';
  Circle.Radius := 2;
  var Square := TSquare.Create;
  Square.Side := 3;
  Config.Shapes := [Circle, Square];
  Config.Main := Circle;
  Compare<TConfig>('subtypes', Config, Defaults, True);
  CompareRead<TConfig>('subtypes', TJson.Serialize<TConfig>(Config), TConfig, Defaults);
  CompareRead<TConfig>('an instance read into', '{"Options": {"Level": 4}}', TConfig, Defaults);
  // The classes chosen
  // by the type key wherever it is, and the errors of the type key
  CompareRead<TConfig>('subtypes', '{"Options": {"Level": 4}, "Shapes": [{"Side": 1, ' +
    '"kind": "TSquare"}, {"kind": "hexagon"}, {"Name": "x"}], "Main": null}', TConfig,
    Defaults);
  Config.Free;
end.
