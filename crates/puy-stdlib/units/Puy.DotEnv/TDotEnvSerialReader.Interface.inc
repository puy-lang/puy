type
  TDotEnvReaderState = (dersTop, dersKey, dersValue, dersArray, dersElement, dersDone);

  // Read the table as one object of text values. A member can also be read as an array
  // by asking for its comma-separated elements.
  TDotEnvSerialReader = class(TSerialReader)
  private
    FEnv: TDotEnv;
    FKeys: TArray<string>;
    FState: TDotEnvReaderState;
    FNextKey: Integer;
    FValue: string;
    FArrayText: string;
    FNextPart: Integer;
    procedure Invalid(const Call: string);
    function TakeText(out S: string): Boolean;
    function Bad(Kind: TSerialErrorKind; const At, Message: string): Boolean;
    function TryReadReal(const TypeName: string; out V: Double): Boolean;
  public
    constructor Create(const Env: TDotEnv; const Options: TSerialOptions);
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
