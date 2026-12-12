type
  TDotEnvOptions = record
    Expand: Boolean;
    Serial: TSerialOptions;
    class function Default: TDotEnvOptions; static;
  end;

  EDotEnvParseError = class(Exception)
  private
    FLine: Integer;
    FColumn: Integer;
  public
    constructor Create(const Reason: string; ALine, AColumn: Integer);
    property Line: Integer read FLine;
    property Column: Integer read FColumn;
  end;

  TDotEnv = class(TRefObject)
  private
    FEntries: TDictionary<string, string>;
    function GetValue(const Key: string): string;
    function GetKeys: TArray<string>;
    function GetCount: Integer;
  public
    constructor Create;
    destructor Destroy; override;
    class function Parse(const S: string): TDotEnv; overload; static;
    class function Parse(const S: string; const Options: TDotEnvOptions): TDotEnv; overload; static;
    class function Load(const Path: string): TDotEnv; overload; static;
    class function Load(const Path: string; const Options: TDotEnvOptions): TDotEnv; overload;
        static;
    function ContainsKey(const Key: string): Boolean;
    function TryGetValue(const Key: string; out Value: string): Boolean;
    procedure ApplyToEnvironment(Overwrite: Boolean = False);
    function Deserialize<T>: T; overload;
    function Deserialize<T>(const Options: TDotEnvOptions): T; overload;
    property Values[const Key: string]: string read GetValue; default;
    property Keys: TArray<string> read GetKeys;
    property Count: Integer read GetCount;
  end;

const
  DotEnvShapes = [TSerialShape.ssArray];
