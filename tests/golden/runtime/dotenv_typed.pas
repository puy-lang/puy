// puy-test: test-fs, clock=100
program DotEnvTyped;

// Typed members use Puy.Serialization on the table and split arrays by commas. Load reads
// the installed file system and ApplyToEnvironment alone writes the isolate's environment.
uses
  System.SysUtils, System.IOUtils, System.Generics.Collections, Puy.DotEnv, Puy.OS,
  Puy.Serialization, Puy.Testing;

type
  TColor = (Red, Green, Blue);
  TColors = set of TColor;

  TConfig = record
    [Required]
    DatabaseUrl: string;
    [SerialName('port')]
    [EnvName('APP_PORT')]
    Port: Integer;
    Enabled: Boolean;
    Ratio: Double;
    Color: TColor;
    Hosts: TArray<string>;
    Colors: TColors;
  end;

  TName = record
    ShortName: string;
  end;

  TNumbers = record
    Values: TArray<Integer>;
  end;

  TNested = record
    Values: TArray<TArray<string>>;
  end;

  TCollections = class
  public
    Fixed: array[0..1] of string;
    Names: TList<string>;
    Tags: THashSet<string>;
    Blob: TBytes;
    Message: string;
    constructor Create;
    destructor Destroy; override;
  end;

  TScalars = record
    Amount: Currency;
    Big: UInt64;
    Signed: Int64;
    Ratio: Single;
  end;

constructor TCollections.Create;
begin
  Message := 'default';
end;

destructor TCollections.Destroy;
begin
  WriteLn('destroyed collections');
  Names.Free;
  Tags.Free;
  inherited;
end;

procedure ShowError(const E: ESerializationError);
begin
  WriteLn(E.Message);
  for var Item in E.Errors do
    WriteLn(Item.ToString);
end;

procedure ShowConfig(const Config: TConfig);
begin
  WriteLn(Config.DatabaseUrl, ' ', Config.Port, ' ', Config.Enabled, ' ',
    FloatToStr(Config.Ratio), ' ', Ord(Config.Color));
  WriteLn('hosts: ', Length(Config.Hosts));
  for var Host in Config.Hosts do
    WriteLn('[', Host, ']');
  WriteLn('colors: ', TColor.Red in Config.Colors, ' ', TColor.Blue in Config.Colors);
end;

begin
  var Env := TDotEnv.Parse('DATABASE_URL=local'#10'APP_PORT=42'#10'ENABLED=TrUE'#10 +
    'RATIO=1.25e1'#10'COLOR=Green'#10'HOSTS=" a , , b '#9', "'#10'COLORS=Red, Blue'#10'EXTRA=ok');
  ShowConfig(Env.Deserialize<TConfig>);
  Env := TDotEnv.Parse('DATABASE_URL='#10'HOSTS=" '#9' "');
  ShowConfig(Env.Deserialize<TConfig>);

  var Options := TDotEnvOptions.Default;
  Options.Serial.Naming := TSerialNaming.snCamelCase;
  var Name := TDotEnv.Parse('shortName=camel').Deserialize<TName>(Options);
  WriteLn('custom naming: ', Name.ShortName);
  Options := Default(TDotEnvOptions);
  Name := TDotEnv.Parse('ShortName=declared').Deserialize<TName>(Options);
  WriteLn('zero options: ', Name.ShortName);
  Options := TDotEnvOptions.Default;
  Options.Serial.CaseInsensitiveKeys := True;
  Name := TDotEnv.Parse('short_name=case folded').Deserialize<TName>(Options);
  WriteLn('case-insensitive: ', Name.ShortName);

  try
    TDotEnv.Parse('APP_PORT=x'#10'ENABLED=yes'#10'RATIO=007'#10'COLOR=Purple').Deserialize<TConfig>;
  except
    on E: ESerializationError do
      ShowError(E);
  end;
  try
    TDotEnv.Parse('VALUES=1,,2').Deserialize<TNumbers>;
  except
    on E: ESerializationError do
      ShowError(E);
  end;
  try
    TDotEnv.Parse('VALUES=a,b').Deserialize<TNested>;
  except
    on E: ESerializationError do
      ShowError(E);
  end;
  try
    TDotEnv.Parse('A=1').Deserialize<Integer>;
  except
    on E: ESerializationError do
      ShowError(E);
  end;

  var Collections := TDotEnv.Parse('FIXED=a,b'#10'NAMES=c, d'#10'TAGS=e,e,f'#10'BLOB=aGk=')
    .Deserialize<TCollections>;
  try
    WriteLn('collections: ', Collections.Fixed[0], ' ', Collections.Fixed[1], ' ',
      Collections.Names[1], ' ', Collections.Tags.Count, ' ',
      TEncoding.UTF8.GetString(Collections.Blob), ' ', Collections.Message);
  finally
    Collections.Free;
  end;
  try
    TDotEnv.Parse('NAMES=c, d'#10'TAGS=e,e,f'#10'FIXED=a').Deserialize<TCollections>;
  except
    on E: ESerializationError do
      ShowError(E);
  end;

  var Scalars := TDotEnv.Parse('AMOUNT=-922337203685477.5808'#10'BIG=18446744073709551615'#10 +
    'SIGNED=-9223372036854775808'#10'RATIO=0.5').Deserialize<TScalars>;
  WriteLn('scalar bounds: ', Scalars.Amount, ' ', Scalars.Big, ' ', Scalars.Signed, ' ',
    FloatToStr(Scalars.Ratio));

  TFileSystem.Install(TMemoryFileSystem.Create);
  TFile.WriteAllText('config.env', 'PUY_DOTENV_EXISTING=new'#10'PUY_DOTENV_EMPTY=new'#10 +
    'PUY_DOTENV_FRESH=fresh');
  SetEnvironmentVariable('PUY_DOTENV_EXISTING', 'old');
  SetEnvironmentVariable('PUY_DOTENV_EMPTY', '');
  RemoveEnvironmentVariable('PUY_DOTENV_FRESH');
  Env := TDotEnv.Load('config.env');
  WriteLn('loaded: ', Env.Count, ' ', Env.Values['PUY_DOTENV_FRESH']);
  WriteLn('before apply: [', GetEnvironmentVariable('PUY_DOTENV_FRESH'), ']');
  Env.ApplyToEnvironment;
  WriteLn('without overwrite: ', GetEnvironmentVariable('PUY_DOTENV_EXISTING'), ' [',
    GetEnvironmentVariable('PUY_DOTENV_EMPTY'), '] ', GetEnvironmentVariable('PUY_DOTENV_FRESH'));
  Env.ApplyToEnvironment(True);
  WriteLn('with overwrite: ', GetEnvironmentVariable('PUY_DOTENV_EXISTING'), ' [',
    GetEnvironmentVariable('PUY_DOTENV_EMPTY'), ']');
  try
    TDotEnv.Load('missing.env');
  except
    on E: EFileNotFoundException do
      WriteLn(E.ClassName);
  end;

  RemoveEnvironmentVariable('PUY_DOTENV_AFTER');
  try
    TDotEnv.Parse('PUY_DOTENV_FRESH=written'#10'PUY_DOTENV_INVALID=a'#0'b'#10'PUY_DOTENV_AFTER=a')
      .ApplyToEnvironment(True);
  except
    on E: EArgumentException do
      WriteLn(E.ClassName, ': ', GetEnvironmentVariable('PUY_DOTENV_FRESH'), ' [',
        GetEnvironmentVariable('PUY_DOTENV_AFTER'), ']');
  end;
end.
