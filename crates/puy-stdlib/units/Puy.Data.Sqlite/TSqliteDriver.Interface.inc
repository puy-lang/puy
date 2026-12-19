type
  // The journal of the database (PRAGMA journal_mode). jmDefault keeps the one the database has.
  TSqliteJournalMode = (jmDefault, jmDelete, jmTruncate, jmPersist, jmMemory, jmWal, jmOff);
  // How BeginTransaction starts a transaction that may write (BEGIN DEFERRED / IMMEDIATE /
  // EXCLUSIVE).
  TSqliteTransactionMode = (tmDeferred, tmImmediate, tmExclusive);
  // Where a database file lives while it is open: SQLite reads and writes the file (ssDirect),
  // or the file is read whole into memory and written back at each commit (ssInMemory).
  TSqliteStorage = (ssDirect, ssInMemory);

  // How TSqliteDriver opens its connections (docs/spec/stdlib/Puy.Data.Sqlite/README.md 2).
  TSqliteOptions = record
    // How long a statement waits for a lock another connection holds before ESqliteBusyError.
    BusyTimeout: TTimeSpan;
    JournalMode: TSqliteJournalMode;
    ForeignKeys: Boolean;
    ReadOnly: Boolean;
    CreateIfMissing: Boolean;
    TransactionMode: TSqliteTransactionMode;
    // The most rows a query reads from the connection's thread at a time (1 to 65536; 0: 256).
    FetchRows: Integer;
    // A batch of rows ends once its texts and blobs reach this many bytes (1024 to 64MiB;
    // 0: 64KiB).
    FetchBytes: Integer;
    Storage: TSqliteStorage;
    // The most bytes a database of ssInMemory may have (64KiB to 1GiB; 0: 64MiB).
    InMemoryLimit: Integer;
    // 5 seconds, the database's journal, foreign keys on, read and write, created if missing,
    // IMMEDIATE, 256 rows or 64KiB a batch, ssDirect, 64MiB for ssInMemory.
    class function Default: TSqliteOptions; static;
  end;

  // The driver of SQLite. The connection string is a file name, `:memory:`, or a URI of SQLite
  // (`file:app.db?mode=ro`).
  TSqliteDriver = class(TDbDriver)
  private
    FOptions: TSqliteOptions;
  public
    // With TSqliteOptions.Default.
    constructor Create; overload;
    constructor Create(const Options: TSqliteOptions); overload;
    function Connect(const ConnectionString: string): TDbDriverConnection; override;
    // Name in double quotes, the double quotes in it doubled.
    function QuoteIdentifier(const Name: string): string; override;
    // 1 for an in-memory database or ssInMemory (each connection would have a database of its
    // own), and for a file of the program's file system; else 0.
    function MaxConnections(const ConnectionString: string): Integer; override;
    property Options: TSqliteOptions read FOptions;
  end;
