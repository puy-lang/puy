type
  // Writes the values of a TSerialWriter as a DOM (docs/spec/stdlib/Puy.Json/README.md 2.3): a
  // number holds the digits the JSON writer writes for it, so that the tree's ToJSON is the text
  // TJson.Serialize<T> makes.
  TJSONValueSerialWriter = class(TSerialWriter)
  private
    FStack: TArray<TJSONValue>;
    FNames: TArray<string>;
    FDepth: Integer;
    FRoot: TJSONValue;
    FDone: Boolean;
    procedure InvalidCall(const Reason: string);
    procedure Add(const V: TJSONValue);
    procedure Push(const V: TJSONValue);
    procedure Pop(IsObject: Boolean);
    procedure AddNumber(const Text: string);
    procedure AddReal(V: Double; IsSingle: Boolean);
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
    procedure WriteNumber(const Text: string); override;
    function Format: TSerialFormat; override;
    // The top-level value written (nil until it is written to its end)
    function Value: TJSONValue;
  end;

  // Reads the values of a TSerialReader from a DOM (2.3): the tree walked as the tokens of its
  // JSON text, read by the rules of TJsonSerialReader (the places are those in the tree; the
  // tree has no syntax errors and no duplicate keys).
  TJSONValueSerialReader = class(TJsonSerialReader)
  private
    FTokens: TArray<TJsonSerialReader.TToken>;
    FNext: Integer;
  protected
    procedure ReadToken; override;
  public
    constructor Create(const Value: TJSONValue; const Options: TSerialOptions);
  end;

  // A member of the type TJSONValue (or a descendant) in a typed conversion (3): the value
  // embedded as it is. The code the compiler generates and the path through RTTI call these;
  // not meant to be called by hand.
  TJsonDom = class sealed
  public
    class procedure WriteValue(const W: TSerialWriter; const V: TJSONValue); static;
    // The next value as a tree; False (the error recorded, the value skipped) when it is not of
    // the kind of StaticClass (TJSONObject, TJSONArray, …)
    class function ReadValue(
      const R: TSerialReader;
      StaticClass: TClass;
      out V: TJSONValue
    ): Boolean; static;
    // Gives TSerialRtti WriteValue, and sets SerialJsonText (called by the body the compiler
    // makes for SerialRttiUseJson<T> and SerialLogUseJson<T>)
    class procedure UseInRtti; static;
    // Gives TSerialRtti ReadValue (the same for SerialRttiReadJson<T>)
    class procedure ReadInRtti; static;
  end;
