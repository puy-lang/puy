program DataRows;

// The rows of a query read into records and classes (docs/spec/stdlib/Puy.Data/README.md 3.5)
// over a fake driver that answers each SQL text with rows set up here: the names of the columns
// matched ignoring case, [SerialNaming] and [SerialName], missing columns and [Required],
// unknown columns and [DenyUnknownKeys], NULL and Nullable<T>, two columns for one member, the
// values read as the Get* functions read them, QueryOne<T>, QueryOneOrDefault<T>,
// QueryValue<T> and Rows.Read<T>.

uses
  System.SysUtils, System.Generics.Collections, Puy.Serialization, Puy.Data;

type
  // The rows the driver answers a SQL text with
  TFakeResult = class(TRefObject)
  public
    Names: TArray<string>;
    Rows: TArray<TArray<TDbValue>>;
  end;

  TFakeRows = class(TDbDriverRows)
  private
    FResult: TFakeResult;
    FIndex: Integer;
  public
    constructor Create(const R: TFakeResult);
    function ColumnCount: Integer; override;
    function ColumnName(Index: Integer): string; override;
    function Next: Boolean; override;
    function Value(Index: Integer): TDbValue; override;
    procedure Close; override;
  end;

  TFakeStatement = class(TDbDriverStatement)
  private
    FSQL: string;
  public
    constructor Create(const SQL: string);
    procedure Bind(Index: Integer; const Value: TDbValue); override;
    procedure BindName(const Name: string; const Value: TDbValue); override;
    function Execute: TDbExecResult; override;
    function Query: TDbDriverRows; override;
    procedure Reset; override;
    procedure Close; override;
  end;

  TFakeConnection = class(TDbDriverConnection)
  public
    function Prepare(const SQL: string): TDbDriverStatement; override;
    procedure BeginTx(const Options: TDbTxOptions); override;
    procedure Commit; override;
    procedure Rollback; override;
    procedure Close; override;
  end;

  TFakeDriver = class(TDbDriver)
  public
    function Connect(const ConnectionString: string): TDbDriverConnection; override;
    function QuoteIdentifier(const Name: string): string; override;
  end;

  TUser = record
    Id: Int64;
    Name: string;
    Age: Integer;
  end;

  TUserObj = class
  public
    Id: Int64;
    Name: string;
    destructor Destroy; override;
  end;

  [SerialNaming(TSerialNaming.snSnakeCase)]
  TAccount = record
    UserName: string;
    [SerialName('mail')]
    EmailAddress: string;
  end;

  TNeedsAge = record
    Name: string;
    [Required]
    Age: Integer;
  end;

  [DenyUnknownKeys]
  TStrict = record
    Name: string;
  end;

  TMaybe = record
    Name: string;
    Age: Nullable<Integer>;
  end;

  TColor = (Red, Green);

  TValues = record
    Flag: Boolean;
    Small: Byte;
    Price: Currency;
    Ratio: Double;
    Data: TBytes;
    Color: TColor;
    At: TInstant;
  end;

  TDates = record
    Stamp: TDateTime;
    Day: TDate;
    Clock: TTime;
    Number: Double;
  end;

var
  Results: TDictionary<string, TFakeResult>;

procedure Answer(const SQL: string; const Names: array of string;
  const Rows: array of TArray<TDbValue>);
begin
  var R := TFakeResult.Create;
  for var N in Names do
    R.Names := R.Names + [N];
  for var Row in Rows do
    R.Rows := R.Rows + [Row];
  Results.AddOrSetValue(SQL, R);
end;

function I(V: Int64): TDbValue;
begin
  Result := TDbValue.FromInt64(V);
end;

function T(const V: string): TDbValue;
begin
  Result := TDbValue.FromText(V);
end;

function F(V: Double): TDbValue;
begin
  Result := TDbValue.FromDouble(V);
end;

function N: TDbValue;
begin
  Result := TDbValue.Null;
end;

constructor TFakeRows.Create(const R: TFakeResult);
begin
  inherited Create;
  FResult := R;
  FIndex := -1;
end;

function TFakeRows.ColumnCount: Integer;
begin
  Result := Length(FResult.Names);
end;

function TFakeRows.ColumnName(Index: Integer): string;
begin
  Result := FResult.Names[Index];
end;

function TFakeRows.Next: Boolean;
begin
  Inc(FIndex);
  Result := FIndex < Length(FResult.Rows);
end;

function TFakeRows.Value(Index: Integer): TDbValue;
begin
  Result := FResult.Rows[FIndex][Index];
end;

procedure TFakeRows.Close;
begin
end;

constructor TFakeStatement.Create(const SQL: string);
begin
  inherited Create;
  FSQL := SQL;
end;

procedure TFakeStatement.Bind(Index: Integer; const Value: TDbValue);
begin
  WriteLn('  [driver] bind ', Index, ' ', Value.ToString);
end;

procedure TFakeStatement.BindName(const Name: string; const Value: TDbValue);
begin
  WriteLn('  [driver] bind ', Name, ' ', Value.ToString);
end;

function TFakeStatement.Execute: TDbExecResult;
begin
  Result := Default(TDbExecResult);
end;

function TFakeStatement.Query: TDbDriverRows;
begin
  Result := TFakeRows.Create(Results[FSQL]);
end;

procedure TFakeStatement.Reset;
begin
end;

procedure TFakeStatement.Close;
begin
end;

function TFakeConnection.Prepare(const SQL: string): TDbDriverStatement;
begin
  Result := TFakeStatement.Create(SQL);
end;

procedure TFakeConnection.BeginTx(const Options: TDbTxOptions);
begin
end;

procedure TFakeConnection.Commit;
begin
end;

procedure TFakeConnection.Rollback;
begin
end;

procedure TFakeConnection.Close;
begin
end;

function TFakeDriver.Connect(const ConnectionString: string): TDbDriverConnection;
begin
  Result := TFakeConnection.Create;
end;

function TFakeDriver.QuoteIdentifier(const Name: string): string;
begin
  Result := '"' + Name + '"';
end;

destructor TUserObj.Destroy;
begin
  WriteLn('  free TUserObj ', Id);
  inherited;
end;

procedure Show(E: Exception);
begin
  WriteLn('  ', E.ClassName, ': ', E.Message);
end;

var
  Db: TDatabase;

procedure Records;
begin
  WriteLn('records:');
  // The case of the names does not matter; the order of the columns does not either
  Answer('users', ['NAME', 'id', 'Age'], [[T('Alice'), I(1), I(30)], [T('Bob'), I(2), I(25)]]);
  for var U in Db.QueryAll<TUser>('users') do
    WriteLn('  ', U.Id, ' ', U.Name, ' ', U.Age);
  // No rows
  Answer('none', ['id'], []);
  WriteLn('  rows: ', Length(Db.QueryAll<TUser>('none')));
  // Arguments, by position and by name
  WriteLn('  ', Length(Db.QueryAll<TUser>('users', [20])));
  WriteLn('  ', Length(Db.QueryAll<TUser>('users', TDbArgs.Create.Add('age', 20))));
end;

procedure Classes;
begin
  WriteLn('classes:');
  Answer('objs', ['id', 'name'], [[I(1), T('Alice')], [I(2), T('Bob')]]);
  var Objs := Db.QueryAll<TUserObj>('objs');
  for var O in Objs do
    WriteLn('  ', O.Id, ' ', O.Name);
  for var O in Objs do
    O.Free;
  // The instances read before an error are freed
  Answer('objs bad', ['id', 'name'], [[I(1), T('Alice')], [I(2), I(5)]]);
  try
    Db.QueryAll<TUserObj>('objs bad');
  except
    on E: EDbError do Show(E);
  end;
end;

procedure Names;
begin
  WriteLn('names:');
  Answer('accounts', ['user_name', 'MAIL'], [[T('alice'), T('a@example.com')]]);
  var A := Db.QueryOne<TAccount>('accounts');
  WriteLn('  ', A.UserName, ' ', A.EmailAddress);
  // UserName is user_name: a column UserName is unknown and skipped
  Answer('accounts declared', ['UserName'], [[T('alice')]]);
  WriteLn('  [', Db.QueryOne<TAccount>('accounts declared').UserName, ']');
end;

procedure MissingAndUnknown;
begin
  WriteLn('missing and unknown columns:');
  // A missing column leaves the member as it was; an unknown one is skipped
  Answer('partial', ['name', 'extra'], [[T('Alice'), I(9)]]);
  var U := Db.QueryOne<TUser>('partial');
  WriteLn('  ', U.Id, ' ', U.Name, ' ', U.Age);
  try
    Db.QueryOne<TNeedsAge>('partial');
  except
    on E: EDbError do Show(E);
  end;
  try
    Db.QueryOne<TStrict>('partial');
  except
    on E: EDbError do Show(E);
  end;
  Answer('two unknown', ['name', 'a', 'b'], [[T('Alice'), I(1), I(2)]]);
  try
    Db.QueryOne<TStrict>('two unknown');
  except
    on E: EDbError do Show(E);
  end;
end;

procedure Nulls;
begin
  WriteLn('NULL:');
  Answer('maybe', ['name', 'age'], [[T('Alice'), N], [T('Bob'), I(25)]]);
  for var M in Db.QueryAll<TMaybe>('maybe') do
    WriteLn('  ', M.Name, ' ', M.Age.HasValue, ' ', M.Age.GetValueOrDefault);
  try
    Db.QueryAll<TUser>('maybe');
  except
    on E: EDbError do Show(E);
  end;
  Answer('null name', ['name'], [[N]]);
  try
    Db.QueryAll<TUser>('null name');
  except
    on E: EDbError do Show(E);
  end;
end;

procedure TwoColumns;
begin
  WriteLn('two columns for one member:');
  Answer('case', ['name', 'NAME'], [[T('a'), T('b')]]);
  try
    Db.QueryOne<TUser>('case');
  except
    on E: EDbError do Show(E);
  end;
  Answer('same', ['id', 'name', 'id'], [[I(1), T('a'), I(2)]]);
  try
    Db.QueryOne<TUser>('same');
  except
    on E: EDbError do Show(E);
  end;
  // Neither goes to a member: no error
  Answer('unread', ['name', 'x', 'X'], [[T('a'), I(1), I(2)]]);
  WriteLn('  ', Db.QueryOne<TUser>('unread').Name);
end;

procedure Values;
begin
  WriteLn('values:');
  Answer('values', ['flag', 'small', 'price', 'ratio', 'data', 'color', 'at'],
    [[I(1), I(200), T('12.5'), I(3), T('hi'), T('Green'), T('2026-11-01T12:00:00+09:00')],
     [I(0), I(0), I(7), F(0.5), TDbValue.FromBlob([1, 2]), T('Red'),
      T('2026-11-01T03:04:05.123Z')]]);
  for var V in Db.QueryAll<TValues>('values') do
    WriteLn('  ', V.Flag, ' ', V.Small, ' ', FloatToStr(V.Price), ' ', FloatToStr(V.Ratio), ' ',
      Length(V.Data), ' ', Ord(V.Color), ' ', V.At.ToString);
  // The kinds the Get* functions refuse, and the checks of the rules
  Answer('values text', ['ratio'], [[T('1.5')]]);
  Answer('values bool', ['flag'], [[I(2)]]);
  Answer('values byte', ['small'], [[I(300)]]);
  Answer('values color', ['color'], [[T('Blue')]]);
  Answer('values both', ['small', 'color'], [[I(300), T('Blue')]]);
  var Qs: TArray<string> := ['values text', 'values bool', 'values byte', 'values color', 'values both'];
  for var Q in Qs do
    try
      Db.QueryOne<TValues>(Q);
    except
      on E: EDbError do Show(E);
    end;
end;

procedure Dates;
begin
  WriteLn('dates:');
  Answer('dates', ['stamp', 'day', 'clock', 'number'],
    [[T('2026-11-01 12:04:05.123'), T('2026-11-01'), T('1899-12-30T06:00'), F(1.5)]]);
  var D := Db.QueryOne<TDates>('dates');
  WriteLn('  ', DateTimeToStr(D.Stamp), ' ', DateTimeToStr(D.Day), ' ',
    FloatToStr(D.Clock), ' ', FloatToStr(D.Number));
  // A Double is read as a number, not as a date and time
  Answer('dates number text', ['number'], [[T('2026-11-01')]]);
  Answer('dates stamp number', ['stamp'], [[F(1.5)]]);
  Answer('dates stamp offset', ['stamp'], [[T('2026-11-01T12:00:00Z')]]);
  var Qs: TArray<string> := ['dates number text', 'dates stamp number', 'dates stamp offset'];
  for var Q in Qs do
    try
      Db.QueryOne<TDates>(Q);
    except
      on E: EDbError do Show(E);
    end;
end;

procedure One;
begin
  WriteLn('QueryOne:');
  Answer('one', ['id', 'name'], [[I(1), T('Alice')]]);
  Answer('two', ['id', 'name'], [[I(1), T('Alice')], [I(2), T('Bob')]]);
  WriteLn('  ', Db.QueryOne<TUser>('one').Name);
  try
    Db.QueryOne<TUser>('none');
  except
    on E: EDbError do Show(E);
  end;
  try
    Db.QueryOne<TUser>('two');
  except
    on E: EDbError do Show(E);
  end;
  WriteLn('  [', Db.QueryOneOrDefault<TUser>('none').Name, ']');
  WriteLn('  ', Db.QueryOneOrDefault<TUser>('one').Name);
  WriteLn('  ', Db.QueryOneOrDefault<TUserObj>('none') = nil);
  try
    Db.QueryOneOrDefault<TUser>('two');
  except
    on E: EDbError do Show(E);
  end;
  // The instance read before the second row is found is freed
  Answer('two objs', ['id'], [[I(7)], [I(8)]]);
  try
    Db.QueryOne<TUserObj>('two objs');
  except
    on E: EDbError do Show(E);
  end;
end;

procedure Value;
begin
  WriteLn('QueryValue:');
  Answer('count', ['count(*)'], [[I(42)]]);
  WriteLn('  ', Db.QueryValue<Integer>('count'));
  WriteLn('  ', Db.QueryValue<Int64>('count', [1]));
  Answer('name', ['name'], [[T('Alice')]]);
  WriteLn('  ', Db.QueryValue<string>('name'));
  Answer('null', ['x'], [[N]]);
  WriteLn('  ', Db.QueryValue<Nullable<Integer>>('null').HasValue);
  var Qs: TArray<string> := ['null', 'none', 'two', 'one'];
  for var Q in Qs do
    try
      Db.QueryValue<Integer>(Q);
    except
      on E: EDbError do Show(E);
    end;
  Answer('two values', ['n'], [[I(1)], [I(2)]]);
  try
    Db.QueryValue<Integer>('two values');
  except
    on E: EDbError do Show(E);
  end;
  // An error the rules collect names the one column too
  Answer('big', ['n'], [[I(300)]]);
  try
    Db.QueryValue<Byte>('big');
  except
    on E: EDbError do Show(E);
  end;
  try
    Db.QueryValue<TUser>('count');
  except
    on E: EDbError do Show(E);
  end;
end;

procedure ReadRows;
begin
  WriteLn('Rows.Read<T>:');
  var Rows := Db.Query('users');
  try
    Rows.Read<TUser>;
  except
    on E: EDbError do Show(E);
  end;
  while Rows.Next do
  begin
    var U := Rows.Read<TUser>;
    // A row can be read again, and its columns by Get*
    WriteLn('  ', U.Name, ' ', Rows.Read<TUser>.Age, ' ', Rows.GetString('name'));
  end;
end;

begin
  Results := TDictionary<string, TFakeResult>.Create;
  Db := TDatabase.Open(TFakeDriver.Create, '');
  Records;
  Classes;
  Names;
  MissingAndUnknown;
  Nulls;
  TwoColumns;
  Values;
  Dates;
  One;
  Value;
  ReadRows;
  Db.Close;
  Results.Free;
end.
