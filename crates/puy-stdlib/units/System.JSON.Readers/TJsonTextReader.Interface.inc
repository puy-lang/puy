type
  // The reader keeps the reading API; the scanning, the grammar, the duplicate keys and the
  // places of the tokens are in TJsonScanner (System.JSON.Native), which hands the tokens over
  // in batches (docs/design/serialization.md 8.4).
  TJsonTextReader = class(TRefObject)
  private
    FScanner: TJsonScanner;
    FSource: string;
    FTextReader: TTextReader;
    FStream: TStream;
    FOptions: TJSONParseOptions;
    FChars: TArray<Char>;
    FBytes: TBytes;
    FBytesFed: Int64;
    // The current batch: the kinds of its tokens, the texts of those that have one, the index
    // of the current token and of its text, and how the batch ended
    FKinds: TBytes;
    FTexts: TArray<string>;
    FKindCount: Integer;
    FIndex: Integer;
    FTextIndex: Integer;
    FStatus: Byte;
    FDone: Boolean;
    FOpen: Integer;
    // The current token: its kind (a TJsonToken ordinal, or JsonKindTrue), depth and the index
    // of its text in FTexts
    FKind: Byte;
    FTokenType: TJsonToken;
    FTokenDepth: Integer;
    FTextOf: Integer;
    procedure Init(const Options: TJSONParseOptions);
    procedure InitTextReader(const TextReader: TTextReader; const Options: TJSONParseOptions);
    procedure InitStream(const Stream: TStream; const Options: TJSONParseOptions);
    procedure Feed;
    function Fill: Boolean;
    procedure RaiseError;
    procedure Take(Index: Integer);
    function NextBatch: Boolean;
    function GetText: string;
    function GetValue: TValue;
    function GetPath: string;
    function GetLine: Integer;
    function GetColumn: Integer;
    function GetOffset: Int64;
  public
    constructor Create(const TextReader: TTextReader); overload;
    constructor Create(const TextReader: TTextReader; const Options: TJSONParseOptions); overload;
    constructor Create(const S: string); overload;
    constructor Create(const S: string; const Options: TJSONParseOptions); overload;
    constructor Create(const Stream: TStream); overload;
    constructor Create(const Stream: TStream; const Options: TJSONParseOptions); overload;
    function Read: Boolean;
    procedure Skip;
    property TokenType: TJsonToken read FTokenType;
    property Value: TValue read GetValue;
    property Text: string read GetText;
    property Depth: Integer read FTokenDepth;
    property Path: string read GetPath;
    property Line: Integer read GetLine;
    property Column: Integer read GetColumn;
    property Offset: Int64 read GetOffset;
    property Options: TJSONParseOptions read FOptions;
  end;
