type
  // The reader of a format, read in order (pull): Peek tells the kind of the next value, a
  // ReadXxx reads it or, when the value does not fit, records an error, skips the value and
  // returns False. The base class keeps the place of the next value (Path) and the errors; a
  // format calls the protected methods as it enters and leaves objects and arrays.
  TSerialReader = class abstract(TRefObject)
  private type
    TFrame = record
      IsObject: Boolean;
      Path: string;
      Index: Int64;
    end;
  private
    FOptions: TSerialOptions;
    FPath: string;
    FFrames: TArray<TFrame>;
    FDepth: Integer;
    FErrors: TArray<TSerialError>;
    FErrorCount: Integer;
    function GetErrors: TArray<TSerialError>;
  protected
    // Record an object or array just entered, the key of the next value, the next element of
    // the array, and the object or array just left.
    procedure Entered(IsObject: Boolean);
    procedure Named(const Name: string);
    procedure NextIndex;
    procedure Left;
    // Whether the value being read is in an object, and in an array
    function InObject: Boolean;
    function InArray: Boolean;
    // The errors recorded so far followed by Error (for the error that stops the reading)
    function ErrorsAnd(const Error: TSerialError): TArray<TSerialError>;
    // Whether Text has the form of a JSON integer -?(0|[1-9][0-9]*)
    class function IsIntegerText(const Text: string): Boolean; static;
    // The sign and magnitude of Text in the form of a JSON integer -?(0|[1-9][0-9]*); False
    // when Text is not in that form or the magnitude does not fit in UInt64.
    class function TryParseInteger(const Text: string; out Negative: Boolean;
      out Magnitude: UInt64): Boolean; static;
    // S as a message shows a value: its first 100 code points, followed by an ellipsis when it
    // is longer
    class function ShownValue(const S: string): string; static;
    // The errors recorded so far
    property Errors: TArray<TSerialError> read GetErrors;
  public
    constructor Create(const Options: TSerialOptions);
    function Peek: TSerialKind; virtual; abstract;
    function BeginObject: Boolean; virtual; abstract;
    function NextName(out Name: string): Boolean; virtual; abstract;
    function BeginArray: Boolean; virtual; abstract;
    function NextElement: Boolean; virtual; abstract;
    function TryReadNull: Boolean; virtual; abstract;
    function ReadBoolean(out V: Boolean): Boolean; virtual; abstract;
    function ReadInt64(out V: Int64): Boolean; virtual; abstract;
    function ReadUInt64(out V: UInt64): Boolean; virtual; abstract;
    function ReadDouble(out V: Double): Boolean; virtual; abstract;
    function ReadSingle(out V: Single): Boolean; virtual; abstract;
    function ReadCurrency(out V: Currency): Boolean; virtual; abstract;
    function ReadString(out V: string): Boolean; virtual; abstract;
    function ReadBytes(out V: TBytes): Boolean; virtual; abstract;
    function ReadDateTime(out V: TDateTime): Boolean; virtual; abstract;
    function ReadInstant(out V: TInstant): Boolean; virtual; abstract;
    function ReadNumberText(out Text: string): Boolean; virtual; abstract;
    function PeekObjectKey(const Key: string; out Value: string): Boolean; virtual; abstract;
    procedure Skip; virtual; abstract;
    // Records an error; raises ESerializationError when Options.MaxErrors are recorded.
    procedure AddError(Kind: TSerialErrorKind; const Path, Message: string);
    // Called after the value is read: raises ESerializationError when an error was recorded.
    procedure Finish; virtual;
    function Format: TSerialFormat; virtual; abstract;
    // The place of a member or an element of the object or array being read
    function ChildPath(const Name: string): string; overload;
    function ChildPath(Index: Int64): string; overload;
    property Options: TSerialOptions read FOptions;
    // The place of the next value as a JSON Pointer ('' for the top-level value)
    property Path: string read FPath;
    property ErrorCount: Integer read FErrorCount;
  end;
