type
  // The writer of a format: the code that converts a value calls one method per value, or
  // BeginObject, WriteName and a value for each member, and EndObject, or BeginArray, the
  // elements and EndArray. The base class keeps the place of the next value (Path) and the
  // limit of the depth; a format calls the protected methods around its own writing.
  TSerialWriter = class abstract(TRefObject)
  private
    type
      // An object or array being written and the place of its next value in it: the element
      // Count of an array, the key Name just written in an object (none after its value). The text
      // of the path is built from the frames only when Path is read.
      TFrame = record
        IsObject: Boolean;
        Count: Int64;
        HasName: Boolean;
        Name: string;
      end;
  private
    FOptions: TSerialOptions;
    FFrames: TArray<TFrame>;
    FDepth: Integer;
    function GetPath: string;
  protected
    // Raises ESerializationError (sekDepth) when one more object or array would go past
    // Options.MaxDepth; call before writing the opening of one.
    procedure CheckDepth;
    // Record an object or array just opened, the name just written, a scalar value just
    // written, and the object or array just closed.
    procedure Opened(IsObject: Boolean);
    procedure Named(const Name: string);
    procedure Written;
    procedure Closed;
    // Raises ESerializationError with one error at Path.
    procedure Fail(Kind: TSerialErrorKind; const Message: string);
    // TSerialRules.DateTimeToString, with an error at Path.
    function DateTimeText(V: TDateTime): string;
  public
    constructor Create(const Options: TSerialOptions);
    procedure BeginObject(const TypeName: string); virtual; abstract;
    procedure WriteName(const Name: string); virtual; abstract;
    procedure EndObject; virtual; abstract;
    procedure BeginArray(Count: Int64); virtual; abstract;
    procedure EndArray; virtual; abstract;
    procedure WriteNull; virtual; abstract;
    procedure WriteBoolean(V: Boolean); virtual; abstract;
    procedure WriteInt64(V: Int64); virtual; abstract;
    procedure WriteUInt64(V: UInt64); virtual; abstract;
    procedure WriteDouble(V: Double); virtual; abstract;
    procedure WriteSingle(V: Single); virtual; abstract;
    procedure WriteCurrency(V: Currency); virtual; abstract;
    procedure WriteString(const V: string); virtual; abstract;
    procedure WriteBytes(const V: TBytes); virtual; abstract;
    procedure WriteDateTime(V: TDateTime); virtual; abstract;
    procedure WriteInstant(V: TInstant); virtual; abstract;
    procedure WriteEnum(const Name: string; Ordinal: Int64); virtual; abstract;
    // A number in the form of JSON: by default WriteInt64 or WriteUInt64 for an integer that
    // fits, WriteDouble for the others.
    procedure WriteNumber(const Text: string); virtual;
    function Format: TSerialFormat; virtual; abstract;
    property Options: TSerialOptions read FOptions;
    // The place of the next value as a JSON Pointer ('' for the top-level value)
    property Path: string read GetPath;
  end;
