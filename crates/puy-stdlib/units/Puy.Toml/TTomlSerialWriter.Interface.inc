type
  // Writes the values of a TSerialWriter as a DOM (docs/spec/stdlib/Puy.Toml/README.md 5.2):
  // the top-level value is a table, a member written as null is left out.
  TTomlSerialWriter = class(TSerialWriter)
  private
    FStack: TArray<TTomlValue>;
    FNames: TArray<string>;
    FDepth: Integer;
    FRoot: TTomlTable;
    FDone: Boolean;
    procedure InvalidCall(const Reason: string);
    procedure Add(const V: TTomlValue);
    procedure Push(const V: TTomlValue);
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
    // The top-level table written (nil until it is written to its end)
    function Table: TTomlTable;
  end;
