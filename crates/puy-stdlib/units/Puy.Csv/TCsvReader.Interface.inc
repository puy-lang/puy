type
  // The line break the writer ends a row with (the reader takes CR LF and LF)
  TCsvLineBreak = (clCrLf, clLf);

  // The dialect and the limits of CSV (docs/spec/stdlib/Puy.Csv/README.md 1): Default gives
  // the defaults (a record of zeros is not them: its Delimiter and Quote are #0).
  TCsvOptions = record
    Delimiter: Char;
    Quote: Char;
    LineBreak: TCsvLineBreak;
    HasHeader: Boolean;
    // 0 or less: 10,000 fields in a row
    MaxFields: Integer;
    // 0 or less: 16 MiB (16,777,216 UTF-16 code units) in a field
    MaxFieldLength: Integer;
    // The options of the typed conversion (TCsv.ReadAll<T> and WriteAll<T>)
    Serial: TSerialOptions;
    class function Default: TCsvOptions; static;
  end;

  // A text that is not CSV: a quoted field not closed, a character after a closing quote, a
  // limit passed, or (where the header is used) a row whose number of fields differs.
  // Line and Column (from 1, in UTF-16 code units) are where the error was found.
  ECsvParseError = class(Exception)
  private
    FLine: Integer;
    FColumn: Integer;
  public
    constructor Create(const Reason: string; ALine, AColumn: Integer);
    property Line: Integer read FLine;
    property Column: Integer read FColumn;
  end;

  // Reads CSV a row at a time from a string or from the bytes of a stream (UTF-8, or UTF-16
  // when a byte order mark says so). With Options.HasHeader the first row is the header, read
  // when Headers or the first ReadRow asks for it.
  TCsvReader = class(TRefObject)
  private
    FOptions: TCsvOptions;
    FMaxFields: Integer;
    FMaxFieldLength: Integer;
    // The source: FText from FPos, or FStream through FBuf
    FText: string;
    FPos: Integer;
    FStream: TStreamReader;
    FBuf: TArray<Char>;
    FBufLen: Integer;
    FBufPos: Integer;
    // The place of the next character
    FLineAt: Integer;
    FColumnAt: Integer;
    FHeaderDone: Boolean;
    FHeaders: TArray<string>;
    FHasRow: Boolean;
    FRow: TArray<string>;
    FLine: Integer;
    // Whether each field of the last row read was quoted
    FQuoted: TArray<Boolean>;
    procedure Init(const Options: TCsvOptions);
    procedure InitText(const S: string);
    procedure InitStream(Stream: TStream);
    function PeekChar: Integer;
    procedure Advance;
    procedure ReadHeader;
    function GetHeaders: TArray<string>;
    function GetField(const Name: string): string;
  protected
    // The next row (FQuoted tells, for each field, whether it was quoted); False at the end of
    // the text. Blank lines are skipped. Line is the line the row starts on.
    function ReadRecord(out Fields: TArray<string>): Boolean;
  public
    constructor Create(const S: string); overload;
    constructor Create(const S: string; const Options: TCsvOptions); overload;
    constructor Create(Stream: TStream); overload;
    constructor Create(Stream: TStream; const Options: TCsvOptions); overload;
    // The next row (after the header with Options.HasHeader); False at the end
    function ReadRow(out Fields: TArray<string>): Boolean;
    property Options: TCsvOptions read FOptions;
    // The fields of the header (empty without Options.HasHeader or for an empty text)
    property Headers: TArray<string> read GetHeaders;
    // The field of the current row under the first column named Name
    property Field[const Name: string]: string read GetField;
    // The line the last row read starts on (0 before the first)
    property Line: Integer read FLine;
  end;
