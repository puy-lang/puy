type
  TCsvSerialReaderState = (csrTop, csrKey, csrValue, csrDone);

  // The reader of Puy.Serialization for CSV (docs/spec/stdlib/Puy.Csv/README.md 4): the rows
  // of a TCsvReader as an array of objects whose keys are the names of the columns. NextRow
  // moves to the next row; the code generated for SerialRead<T> then reads it as one object.
  // A field left unquoted and empty is not a key of the row (the member keeps its value); the
  // values are read from their text in the forms of Puy.Serialization 5.2.
  TCsvSerialReader = class(TSerialReader)
  private
    FReader: TCsvReader;
    FNames: TArray<string>;
    FFields: TArray<string>;
    FQuoted: TArray<Boolean>;
    FState: TCsvSerialReaderState;
    FCol: Integer;
    FStarted: Boolean;
    FTaken: string;
    procedure Invalid(const Call: string);
    // Consume, with the text of the value
    function Text(out S: string): Boolean;
    // Reads the value at hand into FTaken; False (an error recorded) outside a row's object
    function Consume: Boolean;
    function Bad(Kind: TSerialErrorKind; const At, Message: string): Boolean;
    function TryReadReal(const TypeName: string; out V: Double): Boolean;
  public
    constructor Create(
      const Reader: TCsvReader;
      const Names: TArray<string>;
      const Options: TSerialOptions
    );
    // A reader of one row with no fields (the value made from nothing)
    constructor CreateEmpty(const Options: TSerialOptions);
    // Moves to the next row; ECsvParseError when its number of fields is not the number of
    // the names. False at the end.
    function NextRow: Boolean;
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
    function Format: TSerialFormat; override;
  end;

  // The writer of Puy.Serialization for CSV: each value written at the top is a row (an
  // object), kept until WriteTo writes the header and the rows. The columns are the keys in
  // the order they were first written; a key a row does not write is an empty field.
  TCsvSerialWriter = class(TSerialWriter)
  private
    FColumns: TArray<string>;
    FRows: TArray<TArray<string>>;
    FPresent: TArray<TArray<Boolean>>;
    FRowCount: Integer;
    FInRow: Boolean;
    FKey: string;
    FNext: Integer;
    FFields: TArray<string>;
    FSet: TArray<Boolean>;
    procedure Value(const S: string; Present: Boolean);
    procedure Top(const What: string);
  public
    constructor Create(const Options: TSerialOptions); overload;
    // Columns come first, in their order, before the keys the rows add
    constructor Create(const Options: TSerialOptions; const Columns: TArray<string>); overload;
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
    // Writes the header (with Header) and the rows
    procedure WriteTo(const Writer: TCsvWriter; Header: Boolean);
    property Columns: TArray<string> read FColumns;
  end;
