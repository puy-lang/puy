type
  // Reads the values of a TSerialReader from a TJsonTextReader, in order (no DOM). The reader's
  // options (DuplicateKeys, MaxDepth) are as the caller made them. A token read ahead (for
  // Peek, and for PeekObjectKey the rest of an object) is kept and returned in order.
  TJsonSerialReader = class(TSerialReader)
  protected
    type
      TToken = record
        Kind: TJsonToken;
        Text: string;
      end;
  private
    FReader: TJsonTextReader;
    // The tokens after the current one read ahead are Pending[First..Last-1]
    FHasCurrent: Boolean;
    FPending: TArray<TToken>;
    FFirst: Integer;
    FLast: Integer;
    procedure Fetch;
    function Ahead(N: Integer): TToken;
    function CurrentKind: TJsonToken;
    procedure Consume;
    procedure InvalidCall(const Reason: string);
    function Found: string;
    function Mismatch(const Expected: string): Boolean;
    function OutOfRange(const Text, TypeName: string): Boolean;
    function Invalid(const Message: string): Boolean;
    function TryReadReal(out V: Double): Boolean;
  protected
    // The next token, when HasCurrent (kept as two fields, not a TToken, so that reading one
    // copies no record)
    FCurrentKind: TJsonToken;
    FCurrentText: string;
    // Reads the next token of the JSON text into CurrentKind and CurrentText
    // (TJSONValueSerialReader reads those of a tree instead)
    procedure ReadToken; virtual;
    // A reader of the tokens ReadToken gives, without a TJsonTextReader
    constructor CreateTokens(const Options: TSerialOptions);
  public
    constructor Create(const Reader: TJsonTextReader; const Options: TSerialOptions);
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
    property Reader: TJsonTextReader read FReader;
  end;
