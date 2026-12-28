type
  // Writes the values of a TSerialWriter as a DOM (docs/spec/stdlib/Puy.Yaml/README.md 5.3).
  TYamlSerialWriter = class(TSerialWriter)
  private
    // The sequences and mappings being written
    FStack: TArray<TYamlValue>;
    FDepth: Integer;
    // The name just written, whose value comes next, when FHasName
    FName: string;
    FHasName: Boolean;
    FRoot: TYamlValue;
    procedure InvalidCall(const Reason: string);
    procedure Add(const V: TYamlValue);
    procedure Push(const V: TYamlValue);
    procedure Pop(IsObject: Boolean);
  public
    constructor Create(const Options: TSerialOptions);
    procedure BeginObject(const TypeName: string); override;
    procedure WriteName(const Name: string); override;
    procedure EndObject; override;
    procedure BeginArray(Count: Int64); override;
    procedure EndArray; override;
    procedure WriteNull; override;
    procedure WriteBoolean(V: Boolean); override;
    procedure WriteInt64(V: Int64); override;
    procedure WriteUInt64(V: UInt64); override;
    procedure WriteDouble(V: Double); override;
    procedure WriteSingle(V: Single); override;
    procedure WriteCurrency(V: Currency); override;
    procedure WriteString(const V: string); override;
    procedure WriteBytes(const V: TBytes); override;
    procedure WriteDateTime(V: TDateTime); override;
    procedure WriteInstant(V: TInstant); override;
    procedure WriteEnum(const Name: string; Ordinal: Int64); override;
    function Format: TSerialFormat; override;
    // The top-level value written (nil until it is written to its end)
    function Value: TYamlValue;
  end;
