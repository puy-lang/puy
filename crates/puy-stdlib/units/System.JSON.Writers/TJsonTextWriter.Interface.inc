type
  TJsonFormatting = (None, Indented);

  TJsonTextWriter = class(TRefObject)
  private
    FTextWriter: TTextWriter;
    FStream: TStream;
    FBuffer: string;
    // Writing to FBuffer only (no text writer or stream: ToString gives the text)
    FDirect: Boolean;
    // The keys last written, by slot, and their written forms (KeyText)
    FKeys: TArray<string>;
    FKeyForms: TArray<string>;
    FBytesWritten: Integer;
    // The open objects and arrays, one byte each (whether an object, whether it has items), and
    // whether the innermost object has a name written without its value
    FFrames: TBytes;
    FDepth: Integer;
    FHasName: Boolean;
    FRootWritten: Boolean;
    FFormatting: TJsonFormatting;
    FIndentation: Integer;
    FEscapeNonAscii: Boolean;
    FMaxDepth: Integer;
    procedure Init;
    procedure Drain;
    procedure Append(const Text: string);
    procedure AppendChunks(const Text: string);
    procedure NewLine(Depth: Integer);
    function BeforeValue: Boolean;
    function KeyText(const Name: string; Comma: Boolean): string;
    procedure WriteScalar(const Text: string);
    procedure WriteReal(const Text: string);
    procedure StartContainer(IsObject: Boolean; const Opening, CommaOpening: string);
    procedure EndContainer(IsObject: Boolean; const Closing, MethodName: string);
  public
    constructor Create; overload;
    constructor Create(const TextWriter: TTextWriter); overload;
    constructor Create(const Stream: TStream); overload;
    destructor Destroy; override;
    procedure WriteStartObject;
    procedure WriteEndObject;
    procedure WriteStartArray;
    procedure WriteEndArray;
    procedure WritePropertyName(const Name: string);
    procedure WriteValue(const Value: string); overload;
    procedure WriteValue(Value: Int64); overload;
    procedure WriteValue(Value: UInt64); overload;
    procedure WriteValue(Value: Double); overload;
    procedure WriteValue(Value: Single); overload;
    procedure WriteValue(Value: Currency); overload;
    procedure WriteValue(Value: Boolean); overload;
    procedure WriteNull;
    procedure WriteNumber(const Text: string);
    procedure Flush;
    function ToString: string; override;
    property Formatting: TJsonFormatting read FFormatting write FFormatting;
    property Indentation: Integer read FIndentation write FIndentation;
    property EscapeNonAscii: Boolean read FEscapeNonAscii write FEscapeNonAscii;
    property MaxDepth: Integer read FMaxDepth write FMaxDepth;
    property Depth: Integer read FDepth;
  end;
