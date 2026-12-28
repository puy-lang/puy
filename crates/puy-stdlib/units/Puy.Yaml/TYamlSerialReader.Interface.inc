type
  // Reads the values of a TSerialReader from a DOM (docs/spec/stdlib/Puy.Yaml/README.md 5.4).
  TYamlSerialReader = class(TSerialReader)
  private
    // The sequences and mappings entered, and the position of the next key or element in each
    FContainers: TArray<TYamlValue>;
    FPositions: TArray<Integer>;
    FDepth: Integer;
    // The next value to read, when FHasCurrent
    FCurrent: TYamlValue;
    FHasCurrent: Boolean;
    function Current: TYamlValue;
    procedure Consume;
    procedure InvalidCall(const Reason: string);
    procedure Enter(const V: TYamlValue);
    procedure Leave;
    function Mismatch(const Expected: string): Boolean;
    function OutOfRange(const Text, TypeName: string): Boolean;
    function Invalid(const Message: string): Boolean;
    function LargeInteger(out Negative: Boolean; out Magnitude: UInt64): Boolean;
  public
    constructor Create(const Value: TYamlValue; const Options: TSerialOptions);
    function Peek: TSerialKind; override;
    function BeginObject: Boolean; override;
    function NextName(out Name: string): Boolean; override;
    function BeginArray: Boolean; override;
    function NextElement: Boolean; override;
    function TryReadNull: Boolean; override;
    function ReadBoolean(out V: Boolean): Boolean; override;
    function ReadInt64(out V: Int64): Boolean; override;
    function ReadUInt64(out V: UInt64): Boolean; override;
    function ReadDouble(out V: Double): Boolean; override;
    function ReadSingle(out V: Single): Boolean; override;
    function ReadCurrency(out V: Currency): Boolean; override;
    function ReadString(out V: string): Boolean; override;
    function ReadBytes(out V: TBytes): Boolean; override;
    function ReadDateTime(out V: TDateTime): Boolean; override;
    function ReadInstant(out V: TInstant): Boolean; override;
    function ReadNumberText(out Text: string): Boolean; override;
    function PeekObjectKey(const Key: string; out Value: string): Boolean; override;
    procedure Skip; override;
    procedure Finish; override;
    function Format: TSerialFormat; override;
  end;
