type
  // Writes the calls of a TSerialWriter as JSON to a TJsonTextWriter. The writer's settings
  // (Formatting, Indentation, MaxDepth) are as the caller made them.
  TJsonSerialWriter = class(TSerialWriter)
  private
    FWriter: TJsonTextWriter;
    function CallError(const E: EJSONException): ESerializationError;
    procedure WriteText(const V: string);
    procedure WriteReal(V: Double; IsSingle: Boolean);
  public
    constructor Create(const Writer: TJsonTextWriter; const Options: TSerialOptions);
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
    procedure WriteNumber(const Text: string); override;
    function Format: TSerialFormat; override;
    property Writer: TJsonTextWriter read FWriter;
  end;
