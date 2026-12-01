type
  TDbIsolationLevel = (ilDefault, ilReadCommitted, ilRepeatableRead, ilSerializable);

  // How a transaction starts (docs/spec/stdlib/Puy.Data/README.md 5). The value whose fields are
  // all zero is the default.
  TDbTxOptions = record
    ReadOnly: Boolean;
    Isolation: TDbIsolationLevel;
  end;

  // What Exec did: the rows it changed, and the key of the row it inserted last (0 when the
  // driver has none).
  TDbExecResult = record
    RowsAffected: Int64;
    LastInsertId: Int64;
  end;

  TDbDriverConnection = class;
  TDbDriverStatement = class;
  TDbDriverRows = class;

  // The classes a driver inherits (docs/spec/stdlib/Puy.Data/README.md 6). Puy.Data calls them
  // for one task at a time per connection, and keeps the pool, the statement cache and the
  // conversions itself.
  TDbDriver = class abstract(TRefObject)
  public
    function Connect(const ConnectionString: string): TDbDriverConnection; virtual; abstract;
    function QuoteIdentifier(const Name: string): string; virtual; abstract;
    // The most connections the database at ConnectionString takes at once (0: no limit).
    function MaxConnections(const ConnectionString: string): Integer; virtual;
  end;

  TDbDriverConnection = class abstract(TRefObject)
  public
    function Prepare(const SQL: string): TDbDriverStatement; virtual; abstract;
    procedure BeginTx(const Options: TDbTxOptions); virtual; abstract;
    procedure Commit; virtual; abstract;
    procedure Rollback; virtual; abstract;
    // Whether the connection cannot be used any more (asked before it goes back to the pool).
    function IsBroken: Boolean; virtual;
    // Clears what the session kept (called before the connection goes back to the pool).
    procedure ResetSession; virtual;
    procedure Close; virtual; abstract;
  end;

  TDbDriverStatement = class abstract(TRefObject)
  public
    // The number of placeholders (-1: not known).
    function ParamCount: Integer; virtual;
    // Index counts from 1.
    procedure Bind(Index: Integer; const Value: TDbValue); virtual; abstract;
    // Name as written in the call (the name of :name without the colon).
    procedure BindName(const Name: string; const Value: TDbValue); virtual; abstract;
    function Execute: TDbExecResult; virtual; abstract;
    function Query: TDbDriverRows; virtual; abstract;
    // Forgets the bindings and the rows of the last run, to run the statement again.
    procedure Reset; virtual; abstract;
    procedure Close; virtual; abstract;
  end;

  TDbDriverRows = class abstract(TRefObject)
  public
    function ColumnCount: Integer; virtual; abstract;
    // Index counts from 0.
    function ColumnName(Index: Integer): string; virtual; abstract;
    function Next: Boolean; virtual; abstract;
    function Value(Index: Integer): TDbValue; virtual; abstract;
    procedure Close; virtual; abstract;
  end;

  // The drivers registered by name in this isolate (docs/spec/stdlib/Puy.Data/README.md 6.2),
  // for TDatabase.Open(DriverName, …). Nothing is registered until a program registers it.
  TDbDrivers = class abstract
  public
    class procedure Register(const Name: string; const Driver: TDbDriver); static;
    class procedure Unregister(const Name: string); static;
    // The driver registered as Name (nil: none).
    class function Find(const Name: string): TDbDriver; static;
  end;
