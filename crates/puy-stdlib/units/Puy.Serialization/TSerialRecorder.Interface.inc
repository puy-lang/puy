type
  // A writer that records the calls, one line each (the method, a space and the argument), to
  // compare the calls of two paths of the conversion in tests.
  TSerialRecorder = class(TSerialWriter)
  private
    FFormat: TSerialFormat;
    FLines: TArray<string>;
    FCount: Integer;
    procedure Add(const Method, Argument: string);
  public
    constructor Create; overload;
    constructor Create(
      const Options: TSerialOptions;
      AFormat: TSerialFormat = TSerialFormat.sfJson
    ); overload;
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
    // The recorded lines, each followed by LF
    function ToString: string; override;
  end;
