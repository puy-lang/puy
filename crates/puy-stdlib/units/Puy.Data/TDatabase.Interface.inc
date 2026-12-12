type
  // The settings of the pool of a TDatabase (docs/spec/stdlib/Puy.Data/README.md 4.2).
  TDbPoolOptions = record
    // The most connections open at once (0: no limit but the driver's)
    MaxOpen: Integer;
    // The most connections kept open while unused
    MaxIdle: Integer;
    // How long an unused connection is kept (zero: no limit)
    IdleTimeout: TTimeSpan;
    // How long a connection is used from when it was opened (zero: no limit)
    MaxLifetime: TTimeSpan;
    // MaxOpen 10, MaxIdle 2, IdleTimeout 5 minutes, no MaxLifetime.
    class function Default: TDbPoolOptions; static;
  end;

  // The numbers of the pool of a TDatabase (docs/spec/stdlib/Puy.Data/README.md 4.3).
  TDbStats = record
    // The limit in force: the smaller of MaxOpen and the driver's (0: none)
    MaxOpen: Integer;
    Open: Integer;
    InUse: Integer;
    Idle: Integer;
    // The tasks waiting for a connection now
    Waiting: Integer;
    // The waits for a connection so far, and their time together
    WaitCount: Int64;
    WaitDuration: TTimeSpan;
    // The connections closed so far: above MaxIdle, past IdleTimeout, past MaxLifetime, broken
    MaxIdleClosed: Int64;
    IdleTimeoutClosed: Int64;
    LifetimeClosed: Int64;
    BrokenClosed: Int64;
  end;

  // What follows up to TDbRows is the inside of the pool and is not part of the API.

  // A prepared statement of a connection; Busy while a call or a TDbRows uses it, Cached while
  // it is in the connection's cache.
  TDbCachedStatement = class(TRefObject)
  public
    SQL: string;
    Statement: TDbDriverStatement;
    Busy: Boolean;
    Cached: Boolean;
  end;

  // A connection of the pool, with the statements it prepared (the 32 used last).
  TDbPooledConnection = class(TRefObject)
  private
    FCache: TArray<TDbCachedStatement>;
    FCacheCount: Integer;
  public
    Driver: TDbDriverConnection;
    // When it was opened and last given back (TStopwatch.GetTimeStamp: the monotonic clock)
    Created: Int64;
    LastUsed: Int64;
    Broken: Boolean;
    // The statement for SQL, prepared or taken from the cache; Busy until Give.
    function Take(const SQL: string): TDbCachedStatement;
    procedure Give(const S: TDbCachedStatement);
    // Closes the statements and the connection; an error marks nothing and is not raised.
    procedure CloseAll;
  end;

  TDbPool = class;

  // A connection lent by the pool; it goes back when the last reference goes.
  TDbLease = class(TRefObject)
  public
    Pool: TDbPool;
    Conn: TDbPooledConnection;
    // A transaction is open on the connection
    TxOpen: Boolean;
    destructor Destroy; override;
  end;

  TDbPool = class(TRefObject)
  private
    FDriver: TDbDriver;
    FConnectionString: string;
    FOptions: TDbPoolOptions;
    FDriverMax: Integer;
    FIdle: TArray<TDbPooledConnection>;
    FIdleCount: Integer;
    FOpen: Integer;
    FInUse: Integer;
    // The tasks waiting for a connection, first in first out: each waits on its own semaphore,
    // and a connection given back is counted in FInUse for the first before it is woken
    FWaiters: TArray<TSemaphore>;
    FWaiterCount: Integer;
    FClosed: Boolean;
    FStats: TDbStats;
    function Limit: Integer;
    function HasRoom: Boolean;
    procedure RemoveWaiter(const W: TSemaphore);
    procedure Grant;
    procedure ReleasePermit;
    procedure CloseConnection(const C: TDbPooledConnection);
    procedure DropExpired;
  public
    constructor Create(const Driver: TDbDriver; const ConnectionString: string);
    function Acquire: TDbLease;
    procedure GiveBack(const C: TDbPooledConnection);
    procedure SetOptions(const Options: TDbPoolOptions);
    procedure Close;
    function Stats: TDbStats;
  end;

  // The rows of a query (docs/spec/stdlib/Puy.Data/README.md 3.4). The connection it reads from
  // stays lent until the rows end, Close is called, or the last reference goes.
  TDbRows = class(TRefObject)
  private
    FLease: TDbLease;
    FEntry: TDbCachedStatement;
    FRows: TDbDriverRows;
    FNames: TArray<string>;
    FOnRow: Boolean;
    FClosed: Boolean;
    function Where(Index: Integer): string;
    function CurrentValue(Index: Integer): TDbValue;
    // The reader of the current row as an object of its columns, or (Single) of the value of
    // its first column (docs/spec/stdlib/Puy.Data/README.md 3.5)
    function RowReader(Single: Boolean): TSerialReader;
    // Raises EDbError for the errors of reading a row; Column names the column of an error at
    // the top level (the value QueryValue reads), '' for none
    class procedure ReadFailed(const E: ESerializationError; const Column: string); static;
  public
    // Names: the names of the columns, read from Rows by the caller.
    constructor Create(
      const Lease: TDbLease;
      const Entry: TDbCachedStatement;
      const Rows: TDbDriverRows;
      const Names: TArray<string>
    );
    destructor Destroy; override;
    function Next: Boolean;
    procedure Close;
    function ColumnCount: Integer;
    function ColumnName(Index: Integer): string;
    // The index of the first column named Name, ignoring the case of ASCII letters (-1: none).
    function ColumnIndex(const Name: string): Integer;
    function IsNull(Index: Integer): Boolean; overload;
    function IsNull(const Name: string): Boolean; overload;
    function GetValue(Index: Integer): TDbValue; overload;
    function GetValue(const Name: string): TDbValue; overload;
    function GetInt64(Index: Integer): Int64; overload;
    function GetInt64(const Name: string): Int64; overload;
    function GetDouble(Index: Integer): Double; overload;
    function GetDouble(const Name: string): Double; overload;
    function GetString(Index: Integer): string; overload;
    function GetString(const Name: string): string; overload;
    function GetBytes(Index: Integer): TBytes; overload;
    function GetBytes(const Name: string): TBytes; overload;
    function GetBoolean(Index: Integer): Boolean; overload;
    function GetBoolean(const Name: string): Boolean; overload;
    function GetCurrency(Index: Integer): Currency; overload;
    function GetCurrency(const Name: string): Currency; overload;
    function GetDateTime(Index: Integer): TDateTime; overload;
    function GetDateTime(const Name: string): TDateTime; overload;
    function GetInstant(Index: Integer): TInstant; overload;
    function GetInstant(const Name: string): TInstant; overload;
    function GetGUID(Index: Integer): TGUID; overload;
    function GetGUID(const Name: string): TGUID; overload;
    // The current row read into a record or a class by the rules of Puy.Serialization (3.5)
    function Read<T>: T;
  end;

  TDbTransaction = class;

  TDbTxProc = reference to procedure(const Tx: TDbTransaction);

  // What runs SQL: the database (a connection lent for each call), a connection, a transaction.
  TDbExecutor = class abstract(TRefObject)
  private
    function Run(
      const SQL: string;
      const Values: TArray<TDbValue>;
      const Named: TDbArgs
    ): TDbExecResult;
    function Open(
      const SQL: string;
      const Values: TArray<TDbValue>;
      const Named: TDbArgs
    ): TDbRows;
    // The rows read into values of T: all of them, the one row (none: EDbNoRows, or Default(T)
    // when OrDefault), the value of the one column of the one row (3.5)
    class function AllOf<T>(const Rows: TDbRows): TArray<T>; static;
    class function OneOf<T>(const Rows: TDbRows; OrDefault: Boolean): T; static;
    class function ValueOf<T>(const Rows: TDbRows): T; static;
  protected
    // The connection to run on (raises when it cannot be used).
    function Lease: TDbLease; virtual; abstract;
  public
    function Exec(const SQL: string): TDbExecResult; overload;
    function Exec(const SQL: string; const Args: array of const): TDbExecResult; overload;
    function Exec(const SQL: string; const Args: TDbArgs): TDbExecResult; overload;
    function Query(const SQL: string): TDbRows; overload;
    function Query(const SQL: string; const Args: array of const): TDbRows; overload;
    function Query(const SQL: string; const Args: TDbArgs): TDbRows; overload;
    function QueryAll<T>(const SQL: string): TArray<T>; overload;
    function QueryAll<T>(const SQL: string; const Args: array of const): TArray<T>; overload;
    function QueryAll<T>(const SQL: string; const Args: TDbArgs): TArray<T>; overload;
    function QueryOne<T>(const SQL: string): T; overload;
    function QueryOne<T>(const SQL: string; const Args: array of const): T; overload;
    function QueryOne<T>(const SQL: string; const Args: TDbArgs): T; overload;
    function QueryOneOrDefault<T>(const SQL: string): T; overload;
    function QueryOneOrDefault<T>(const SQL: string; const Args: array of const): T; overload;
    function QueryOneOrDefault<T>(const SQL: string; const Args: TDbArgs): T; overload;
    function QueryValue<T>(const SQL: string): T; overload;
    function QueryValue<T>(const SQL: string; const Args: array of const): T; overload;
    function QueryValue<T>(const SQL: string; const Args: TDbArgs): T; overload;
  end;

  // A transaction (docs/spec/stdlib/Puy.Data/README.md 5): rolled back when the last reference
  // goes before Commit or Rollback.
  TDbTransaction = class(TDbExecutor)
  private
    FLease: TDbLease;
    // 0: open, 1: committed, 2: rolled back
    FState: Integer;
    procedure Finish(State: Integer);
  protected
    function Lease: TDbLease; override;
  public
    constructor Create(const ALease: TDbLease; const Options: TDbTxOptions);
    destructor Destroy; override;
    procedure Commit;
    procedure Rollback;
  end;

  // A connection lent by the pool and fixed (docs/spec/stdlib/Puy.Data/README.md 4.4): it goes
  // back at Close or when the last reference goes (and the rows and the transaction made from
  // it are done).
  TDbConnection = class(TDbExecutor)
  private
    FLease: TDbLease;
  protected
    function Lease: TDbLease; override;
  public
    constructor Create(const ALease: TDbLease);
    function BeginTransaction: TDbTransaction; overload;
    function BeginTransaction(const Options: TDbTxOptions): TDbTransaction; overload;
    procedure InTransaction(const Proc: TDbTxProc); overload;
    procedure InTransaction(const Options: TDbTxOptions; const Proc: TDbTxProc); overload;
    procedure Close;
  end;

  // A database: a pool of connections of one driver (docs/spec/stdlib/Puy.Data/README.md 2).
  TDatabase = class(TDbExecutor)
  private
    FPool: TDbPool;
    FDriver: TDbDriver;
    constructor Create(const Driver: TDbDriver; const ConnectionString: string);
  protected
    function Lease: TDbLease; override;
  public
    destructor Destroy; override;
    class function Open(const Driver: TDbDriver; const ConnectionString: string): TDatabase;
        overload; static;
    class function Open(const DriverName, ConnectionString: string): TDatabase; overload; static;
    procedure Ping;
    function Connection: TDbConnection;
    function BeginTransaction: TDbTransaction; overload;
    function BeginTransaction(const Options: TDbTxOptions): TDbTransaction; overload;
    procedure InTransaction(const Proc: TDbTxProc); overload;
    procedure InTransaction(const Options: TDbTxOptions; const Proc: TDbTxProc); overload;
    procedure SetPoolOptions(const Options: TDbPoolOptions);
    function Stats: TDbStats;
    procedure Close;
    property Driver: TDbDriver read FDriver;
  end;
