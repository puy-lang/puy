// ===== TLogger, TLog, Log (docs/spec/stdlib/Puy.Logging/README.md 2, 4) =====

type
  // A named logger with the fields it adds to its records. Immutable: Bind and Logger make new
  // loggers.
  TLogger = class(TRefObject)
  private
    FName: string;
    // The fields of Bind, the latest first
    FFields: TArray<TLogField>;
    // The ordinal of the lowest level written, plus 1 (0: not read from the settings yet)
    FThreshold: Integer;
    procedure Write(Level: TLogLevel; const Msg: string; const Fields: array of const);
    // Write without fields: the empty array is made here, which keeps Trace .. Error small
    // enough to inline.
    procedure WriteMsg(Level: TLogLevel; const Msg: string);
  public
    procedure Trace(const Msg: string); overload;
    procedure Trace(const Msg: string; const Fields: array of const); overload;
    procedure Debug(const Msg: string); overload;
    procedure Debug(const Msg: string; const Fields: array of const); overload;
    procedure Info(const Msg: string); overload;
    procedure Info(const Msg: string; const Fields: array of const); overload;
    procedure Warn(const Msg: string); overload;
    procedure Warn(const Msg: string; const Fields: array of const); overload;
    procedure Error(const Msg: string); overload;
    procedure Error(const Msg: string; const Fields: array of const); overload;
    // Whether a record of the level is written (the settings of the log for the name).
    function IsEnabled(Level: TLogLevel): Boolean;
    // A logger of the same name that adds the fields before its own.
    function Bind(const Fields: array of const): TLogger;
    // The logger Name under this one ('server' -> 'server.db'), with its fields.
    function Logger(const Name: string): TLogger;
    property Name: string read FName;
  end;

  TLog = record
  public
    // The logger Name under the default one (Log.Logger(Name)).
    class function Logger(const Name: string): TLogger; static;
    // Runs Proc with the fields added to the records of the running task, and of the tasks it
    // starts, until Proc returns (inner scopes first).
    class procedure WithFields(const Fields: array of const; const Proc: TProc); static;
    // Sends the records of the isolate to Handler (nil: back to the settings of the log).
    class procedure SetHandler(const Handler: ILogHandler); static;
    // The handler of the isolate: the one set, or else one writing as the settings of the log.
    class function Handler: ILogHandler; static;
  end;

// The default logger of the isolate (the name '').
function Log: TLogger;
