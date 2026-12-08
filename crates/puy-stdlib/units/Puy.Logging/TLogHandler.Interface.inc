// ===== TLogRecord, ILogHandler and the handlers (docs/spec/stdlib/Puy.Logging/README.md 6) =====

type
  // A record of the log as a handler receives it.
  TLogRecord = record
  public
    // The time of the program's clock (the virtual one in a test).
    Time: TInstant;
    Level: TLogLevel;
    // The name of the logger ('' for the default one).
    Logger: string;
    Message: string;
    // The fields of the call, of Bind (the latest first), then of the scopes (the inner first).
    Fields: TArray<TLogField>;
    // The numbers of the task (0: the program task) and of the isolate (0: the main one).
    Task: Int64;
    Isolate: Int64;
  end;

  // Where the records of an isolate go (TLog.SetHandler). The records the settings of the log
  // leave out never reach it; of the others, those Enabled lets through go to Handle, on the
  // task that writes them, before the call of the log returns.
  ILogHandler = interface
    function Enabled(Level: TLogLevel; const Logger: string): Boolean;
    procedure Handle(const Rec: TLogRecord);
  end;

  // Writes the records as text to the writer of the log (the output of the settings).
  TLogTextHandler = class(TInterfacedObject, ILogHandler)
  public
    function Enabled(Level: TLogLevel; const Logger: string): Boolean;
    procedure Handle(const Rec: TLogRecord);
  end;

  TLogJsonOptions = record
  public
    // The keys of the fixed members ('' leaves the member out).
    SchemaKey, TimeKey, LevelKey, LoggerKey, MessageKey, TaskKey, IsolateKey: string;
    // How each level is written ('' writes its default name).
    LevelNames: array[TLogLevel] of string;
    // The keys and level names of puy.log/1.
    class function Default: TLogJsonOptions; static;
  end;

  // Writes the records as JSON Lines to the writer of the log.
  TLogJsonHandler = class(TInterfacedObject, ILogHandler)
  private
    FHasOptions: Boolean;
    FOptions: TLogJsonOptions;
  public
    constructor Create; overload;
    constructor Create(const Options: TLogJsonOptions); overload;
    function Enabled(Level: TLogLevel; const Logger: string): Boolean;
    procedure Handle(const Rec: TLogRecord);
  end;

  // Keeps the records it is given (to look at in a test).
  TLogCapture = class(TInterfacedObject, ILogHandler)
  private
    FRecords: TArray<TLogRecord>;
    FCount: Integer;
    function GetRecords: TArray<TLogRecord>;
  public
    function Enabled(Level: TLogLevel; const Logger: string): Boolean;
    procedure Handle(const Rec: TLogRecord);
    // Forgets the records kept.
    procedure Clear;
    // The records kept, in the order they were given.
    property Records: TArray<TLogRecord> read GetRecords;
    property Count: Integer read FCount;
  end;

  // Gives each record to the handlers whose Enabled lets it through, in order (its own Enabled
  // is always true; each handler's Enabled is asked once per record).
  TLogFanout = class(TInterfacedObject, ILogHandler)
  private
    FHandlers: TArray<ILogHandler>;
  public
    constructor Create(const Handlers: array of ILogHandler);
    function Enabled(Level: TLogLevel; const Logger: string): Boolean;
    procedure Handle(const Rec: TLogRecord);
  end;

// Formats the record as one JSON object, without writing it or adding a line ending.
function LogRecordToJson(const Rec: TLogRecord): string; overload;
function LogRecordToJson(const Rec: TLogRecord; const Options: TLogJsonOptions): string; overload;
