type
  // Writes CSV a row at a time to a string (ToString) or to a stream (UTF-8 without a byte
  // order mark). A field is quoted only when it holds the delimiter, the quote, CR or LF, or
  // starts or ends with a space or a tab; a quote in it is doubled. Every row ends with
  // Options.LineBreak.
  TCsvWriter = class(TRefObject)
  private
    FOptions: TCsvOptions;
    FText: string;
    FStream: TStreamWriter;
    procedure Init(const Options: TCsvOptions);
    procedure InitStream(Stream: TStream);
    function FieldText(const S: string; ForceQuote: Boolean): string;
  protected
    // A row whose fields with Quote[I] are quoted even when the rule does not ask for it
    procedure WriteFields(const Fields: array of string; const Quote: array of Boolean);
  public
    constructor Create; overload;
    constructor Create(const Options: TCsvOptions); overload;
    constructor Create(Stream: TStream); overload;
    constructor Create(Stream: TStream; const Options: TCsvOptions); overload;
    procedure WriteRow(const Fields: array of string);
    // The rows written ('' for a writer to a stream)
    function ToString: string; override;
    property Options: TCsvOptions read FOptions;
  end;
