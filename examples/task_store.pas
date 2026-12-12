program TaskStore;

// A small task tracker kept in an in-memory SQLite database: a table, inserts with
// placeholders, transactions that commit or roll back, query rows read into records, and a
// structured log of every step (written to standard output) that ends with runtime figures.

uses
  Puy.Data,
  Puy.Data.Sqlite,
  Puy.Logging,
  Puy.Runtime,
  System.SysUtils;

type
  TPriority = (Low, Normal, High);

  // One row of the table. The columns are matched to the members by name, and the priority is
  // stored as the name of the enumeration value.
  TWorkItem = record
    Id: Int64;
    Title: string;
    Owner: string;
    Priority: TPriority;
    Done: Boolean;
    Due: TDateTime;
  end;

  // Writes each log record as one line of JSON to standard output. The time, task and isolate
  // are left out so that the lines stay the same from run to run.
  TConsoleLog = class(TInterfacedObject, ILogHandler)
  private
    FOptions: TLogJsonOptions;
  public
    constructor Create;
    function Enabled(Level: TLogLevel; const Logger: string): Boolean;
    procedure Handle(const Rec: TLogRecord);
  end;

  TTaskStore = class(TRefObject)
  private
    FDb: TDatabase;
    FLog: TLogger;
  public
    constructor Create(const Db: TDatabase);
    procedure CreateSchema;
    function Add(const Title, Owner: string; Priority: TPriority; const Due: string): Int64;
    procedure Complete(Id: Int64);
    procedure Reassign(const FromOwner, ToOwner: string);
    function Open: TArray<TWorkItem>;
    function CountDone: Int64;
  end;

constructor TConsoleLog.Create;
begin
  inherited Create;
  FOptions := TLogJsonOptions.Default;
  FOptions.SchemaKey := '';
  FOptions.TimeKey := '';
  FOptions.TaskKey := '';
  FOptions.IsolateKey := '';
end;

function TConsoleLog.Enabled(Level: TLogLevel; const Logger: string): Boolean;
begin
  Result := True;
end;

procedure TConsoleLog.Handle(const Rec: TLogRecord);
begin
  WriteLn('  log ', LogRecordToJson(Rec, FOptions));
end;

constructor TTaskStore.Create(const Db: TDatabase);
begin
  inherited Create;
  FDb := Db;
  FLog := Log.Logger('store');
end;

procedure TTaskStore.CreateSchema;
begin
  FDb.Exec(
    'create table tasks(' +
        'id integer primary key, ' +
        'title text not null unique, ' +
        'owner text not null, ' +
        'priority text not null, ' +
        'done integer not null default 0, ' +
        'due text not null)'
  );
  FLog.Info('schema created', ['table', 'tasks']);
end;

function TTaskStore.Add(
  const Title, Owner: string;
  Priority: TPriority;
  const Due: string
): Int64;
begin
  var R := FDb.Exec(
    'insert into tasks(title, owner, priority, due) values (?, ?, ?, ?)',
    [Title, Owner, Priority.ToString, Due]
  );
  Result := R.LastInsertId;
  FLog.Info('task added', ['id', Result, 'title', Title, 'owner', Owner]);
end;

procedure TTaskStore.Complete(Id: Int64);
begin
  var R := FDb.Exec('update tasks set done = 1 where id = ?', [Id]);
  if R.RowsAffected = 0 then
    FLog.Warn('no such task', ['id', Id])
  else
    FLog.Info('task completed', ['id', Id]);
end;

// Moves every open task of one owner to another and records the move as a task of its own, in
// one transaction: either all of it happens or none of it does.
procedure TTaskStore.Reassign(const FromOwner, ToOwner: string);
begin
  FDb.InTransaction(
    procedure(const Tx: TDbTransaction)
    begin
      var R := Tx.Exec(
        'update tasks set owner = ? where owner = ? and done = 0',
        [ToOwner, FromOwner]
      );
      FLog.Info(
        'tasks moved',
        [
          'count',
          R.RowsAffected,
          LogGroup('reassign', ['from', FromOwner, 'to', ToOwner])
        ]
      );
      Tx.Exec(
        'insert into tasks(title, owner, priority, due) values (?, ?, ?, ?)',
        ['Hand over from ' + FromOwner, ToOwner, TPriority.Normal.ToString, '2026-01-09']
      );
    end
  );
end;

function TTaskStore.Open: TArray<TWorkItem>;
begin
  Result := FDb.QueryAll<TWorkItem>(
    'select id, title, owner, priority, done, due from tasks where done = 0 ' +
        'order by due, id'
  );
end;

function TTaskStore.CountDone: Int64;
begin
  Result := FDb.QueryValue<Int64>('select count(*) from tasks where done = 1');
end;

procedure ShowOpen(const Store: TTaskStore);
begin
  for var Item in Store.Open do
    WriteLn(
      Format(
        '  #%d %-22s %-6s %-6s due %s',
        [
          Item.Id,
          Item.Title,
          Item.Owner,
          Item.Priority.ToString,
          FormatDateTime('yyyy-mm-dd', Item.Due)
        ]
      )
    );
end;

procedure RunTracker(const Db: TDatabase);
begin
  var Store := TTaskStore.Create(Db);
  Store.CreateSchema;

  WriteLn('Adding tasks');
  Store.Add('Write the release notes', 'mika', TPriority.High, '2026-01-05');
  var Review := Store.Add('Review the parser', 'ken', TPriority.Normal, '2026-01-07');
  Store.Add('Update the website', 'ken', TPriority.Low, '2026-01-12');
  Store.Add('Fix the build script', 'ken', TPriority.High, '2026-01-06');

  WriteLn('Completing a task');
  Store.Complete(Review);
  Store.Complete(99);

  WriteLn('Reassigning ken''s tasks to ana');
  Store.Reassign('ken', 'ana');

  // A new task for ken, then the same move again. The hand-over task already exists, so the
  // insert breaks the unique constraint and the whole transaction rolls back: the new task
  // stays with ken.
  Store.Add('Plan the next sprint', 'ken', TPriority.Normal, '2026-01-08');
  WriteLn('Reassigning ken''s tasks to ana again (fails)');
  try
    Store.Reassign('ken', 'ana');
  except
    on E: EDbConstraintError do
      Log.Logger('store').Error('reassign rolled back', ['error', E.Message]);
  end;

  WriteLn('Open tasks');
  ShowOpen(Store);
  WriteLn('Done: ', Store.CountDone);
end;

procedure LogRuntime;
begin
  var S := TRuntime.Snapshot;
  Log.Info(
    'finished',
    [
      LogGroup(
        'runtime',
        [
          'target',
          S.Runtime.Target,
          'isolates',
          S.Process.Isolates,
          'tasks',
          S.Isolate.Tasks,
          'memory_kib',
          S.Isolate.MemoryUsed div 1024,
          'peak_kib',
          S.Isolate.MemoryPeak div 1024
        ]
      )
    ]
  );
end;

begin
  TLog.SetHandler(TConsoleLog.Create);
  var Db := TDatabase.Open(TSqliteDriver.Create, ':memory:');
  try
    Db.Ping;
  except
    on E: ENotSupportedException do
    begin
      // WASI and the browser have no SQLite yet
      WriteLn('SQLite is not available here: ', E.Message);
      Exit;
    end;
  end;
  RunTracker(Db);
  Db.Close;
  LogRuntime;
end.
