program DataBasic;

// Puy.Data over a fake driver written here (docs/spec/stdlib/Puy.Data/README.md): Exec and
// Query, argument conversion including Nullable<T> and [SerialAsOrdinal] (3.3),
// the kinds each Get* accepts and refuses (3.4),
// NULL, the arguments by name, a wrong number of arguments, the columns by index and by name,
// and opening by the name of a registered driver (6.2).

uses
  System.SysUtils, System.DateUtils, System.Rtti, Puy.Data, Puy.Serialization;

type
  TColor = (Red, Green);
  [SerialAsOrdinal] TLevel = (Low, High);
  TLevelLow = TLevel.Low..TLevel.Low;
  TPoint = record
    X, Y: Integer;
  end;

  // A table in memory: the rows inserted, as the driver received them
  TFakeTable = class(TRefObject)
  public
    Rows: TArray<TArray<TDbValue>>;
  end;

  TFakeRows = class(TDbDriverRows)
  private
    FTable: TFakeTable;
    FNames: TArray<string>;
    FIndex: Integer;
  public
    // Raises at the second Next
    FFailNext: Boolean;
    constructor Create(const Table: TFakeTable; const Names: TArray<string>);
    function ColumnCount: Integer; override;
    function ColumnName(Index: Integer): string; override;
    function Next: Boolean; override;
    function Value(Index: Integer): TDbValue; override;
    procedure Close; override;
  end;

  // Counts the ? (or the :name) of its SQL; "insert" adds the values bound as a row, "select a,
  // b from t" reads the rows with the columns a and b.
  TFakeStatement = class(TDbDriverStatement)
  private
    FTable: TFakeTable;
    FSQL: string;
    FValues: TArray<TDbValue>;
  public
    constructor Create(const Table: TFakeTable; const SQL: string);
    function ParamCount: Integer; override;
    procedure Bind(Index: Integer; const Value: TDbValue); override;
    procedure BindName(const Name: string; const Value: TDbValue); override;
    function Execute: TDbExecResult; override;
    function Query: TDbDriverRows; override;
    procedure Reset; override;
    procedure Close; override;
  end;

  TFakeConnection = class(TDbDriverConnection)
  private
    FTable: TFakeTable;
  public
    constructor Create(const Table: TFakeTable);
    function Prepare(const SQL: string): TDbDriverStatement; override;
    procedure BeginTx(const Options: TDbTxOptions); override;
    procedure Commit; override;
    procedure Rollback; override;
    procedure Close; override;
  end;

  TFakeDriver = class(TDbDriver)
  private
    FTable: TFakeTable;
  public
    constructor Create;
    function Connect(const ConnectionString: string): TDbDriverConnection; override;
    function QuoteIdentifier(const Name: string): string; override;
  end;

procedure Log(const S: string);
begin
  WriteLn('  [driver] ', S);
end;

constructor TFakeRows.Create(const Table: TFakeTable; const Names: TArray<string>);
begin
  inherited Create;
  FTable := Table;
  FNames := Names;
  FIndex := -1;
end;

function TFakeRows.ColumnCount: Integer;
begin
  Result := Length(FNames);
end;

function TFakeRows.ColumnName(Index: Integer): string;
begin
  if FNames[Index] = 'bad' then
    raise EDbError.Create('the driver cannot name a column');
  Result := FNames[Index];
end;

function TFakeRows.Next: Boolean;
begin
  if FFailNext and (FIndex = 0) then
    raise EDbConnectionError.Create('the connection was lost while reading');
  Inc(FIndex);
  Result := FIndex < Length(FTable.Rows);
end;

function TFakeRows.Value(Index: Integer): TDbValue;
begin
  if Index < Length(FTable.Rows[FIndex]) then
    Result := FTable.Rows[FIndex][Index]
  else
    Result := TDbValue.Null;
end;

procedure TFakeRows.Close;
begin
  Log('close rows');
end;

constructor TFakeStatement.Create(const Table: TFakeTable; const SQL: string);
begin
  inherited Create;
  FTable := Table;
  FSQL := SQL;
end;

function TFakeStatement.ParamCount: Integer;
begin
  Result := 0;
  for var C in FSQL do
    if (C = '?') or (C = ':') then
      Inc(Result);
end;

procedure TFakeStatement.Bind(Index: Integer; const Value: TDbValue);
begin
  Log('bind ' + IntToStr(Index) + ' ' + Value.ToString);
  if Index > Length(FValues) then
    SetLength(FValues, Index);
  FValues[Index - 1] := Value;
end;

procedure TFakeStatement.BindName(const Name: string; const Value: TDbValue);
begin
  Log('bind ' + Name + ' ' + Value.ToString);
  SetLength(FValues, Length(FValues) + 1);
  FValues[High(FValues)] := Value;
end;

function TFakeStatement.Execute: TDbExecResult;
begin
  Log('execute');
  Result := Default(TDbExecResult);
  if FSQL.StartsWith('insert') then
  begin
    FTable.Rows := FTable.Rows + [FValues];
    Result.RowsAffected := 1;
    Result.LastInsertId := Length(FTable.Rows);
  end;
end;

function TFakeStatement.Query: TDbDriverRows;
begin
  Log('query');
  var Columns := FSQL.Substring(7, FSQL.IndexOf(' from') - 7);
  var Rows := TFakeRows.Create(FTable, Columns.Split([', ']));
  Rows.FFailNext := FSQL.EndsWith('failnext');
  Result := Rows;
end;

procedure TFakeStatement.Reset;
begin
  if FSQL.Contains('bad') then
    Log('reset ''' + FSQL + '''');
  FValues := nil;
end;

procedure TFakeStatement.Close;
begin
  Log('close statement ''' + FSQL + '''');
end;

constructor TFakeConnection.Create(const Table: TFakeTable);
begin
  inherited Create;
  FTable := Table;
end;

function TFakeConnection.Prepare(const SQL: string): TDbDriverStatement;
begin
  Log('prepare ''' + SQL + '''');
  Result := TFakeStatement.Create(FTable, SQL);
end;

procedure TFakeConnection.BeginTx(const Options: TDbTxOptions);
begin
  Log('begin');
end;

procedure TFakeConnection.Commit;
begin
  Log('commit');
end;

procedure TFakeConnection.Rollback;
begin
  Log('rollback');
end;

procedure TFakeConnection.Close;
begin
  Log('close connection');
end;

constructor TFakeDriver.Create;
begin
  inherited Create;
  FTable := TFakeTable.Create;
end;

function TFakeDriver.Connect(const ConnectionString: string): TDbDriverConnection;
begin
  Log('connect');
  Result := TFakeConnection.Create(FTable);
end;

function TFakeDriver.QuoteIdentifier(const Name: string): string;
begin
  Result := '"' + Name.Replace('"', '""') + '"';
end;

procedure Show(E: Exception);
begin
  WriteLn('  ', E.ClassName, ': ', E.Message);
end;

// The Pascal value V as an argument: the value the driver receives, or the error.
procedure Arg(const Name: string; const V: array of const);
begin
  try
    WriteLn('  ', Name, ' -> ', TDbValue.FromValue(V[0]).ToString);
  except
    on E: EDbError do Show(E);
  end;
end;

procedure Arguments;
var
  C: Currency;
  B: TBytes;
  U: UTF8String;
  P: TPoint;
  N: Nullable<Integer>;
  Text: Nullable<string>;
  Level: Nullable<TLevel>;
  Point: Nullable<TPoint>;
  Nested: Nullable<Nullable<Integer>>;
  Unsigned: Nullable<UInt64>;
begin
  WriteLn('arguments:');
  P := Default(TPoint);
  C := 12.5;
  B := [1, 171];
  U := 'ü';
  P.X := 1;
  P.Y := 2;
  Arg('Integer', [42]);
  Arg('Int64', [Int64(-9007199254740993)]);
  Arg('UInt64', [UInt64(9223372036854775807)]);
  Arg('UInt64 too large', [High(UInt64)]);
  Arg('Double', [1.5]);
  Arg('NaN', [StrToFloat('NaN')]);
  Arg('Currency', [C]);
  Arg('Currency 100', [Currency(100)]);
  Arg('Boolean', [True]);
  Arg('Char', ['x']);
  Arg('string', ['it''s']);
  Arg('UTF8String', [U]);
  Arg('enumeration', [TColor.Green]);
  Arg('ordinal enumeration', [TLevel.High]);
  Arg('Ord', [Ord(TColor.Green)]);
  // The distinct types of Double for dates and times are text; a Double stays a real
  Arg('TDateTime', [EncodeDateTime(2026, 11, 1, 12, 4, 5, 123)]);
  Arg('TDate', [TDate(EncodeDate(2026, 11, 1))]);
  Arg('TTime', [TTime(EncodeTime(12, 4, 5, 0))]);
  Arg('Double of a TDateTime', [Double(EncodeDate(2026, 11, 1))]);
  Arg('FromDateTime', [TDbValue.FromDateTime(EncodeDateTime(2026, 11, 1, 12, 4, 5, 123))]);
  Arg('FromDateTime 0 ms', [TDbValue.FromDateTime(EncodeDate(2026, 11, 1))]);
  Arg('TInstant', [TInstant.FromUnixMillis(1761966245123)]);
  Arg('TBytes', [B]);
  Arg('nil', [nil]);
  Arg('TDbValue.Null', [TDbValue.Null]);
  Arg('record', [P]);
  N := 7;
  Arg('nullable integer', [N]);
  WriteLn('  named nullable integer -> ',
    TDbArgs.Create.Add('n', TValue.From<Nullable<Integer>>(N)).Values[0].ToString);
  N := Default(Nullable<Integer>);
  Arg('empty nullable integer', [N]);
  WriteLn('  named empty nullable integer -> ',
    TDbArgs.Create.Add('n', TValue.From<Nullable<Integer>>(N)).Values[0].ToString);
  Text := 'x';
  Arg('nullable string', [Text]);
  Level := TLevel.High;
  Arg('nullable ordinal enumeration', [Level]);
  Point := Default(Nullable<TPoint>);
  Arg('empty nullable record', [Point]);
  Point := P;
  Arg('nullable record', [Point]);
  N := 5;
  Nested := N;
  Arg('nested nullable integer', [Nested]);
  Nested := Default(Nullable<Nullable<Integer>>);
  Arg('empty outer nullable', [Nested]);
  N := Default(Nullable<Integer>);
  Nested := N;
  Arg('empty inner nullable', [Nested]);
  Unsigned := High(UInt64);
  Arg('nullable UInt64 too large', [Unsigned]);
  WriteLn('  named ordinal subrange -> ',
    TDbArgs.Create.Add('s', TValue.From<TLevelLow>(TLevel.Low)).Values[0].ToString);
  try
    TDbValue.FromDateTime(-700000);
  except
    on E: EDbError do Show(E);
  end;
end;

// Reads V as every type: the value, or the error.
procedure ReadAll(const V: TDbValue);
var
  Bytes: TBytes;
begin
  WriteLn(V.ToString, ':');
  try WriteLn('  Int64 ', V.AsInt64) except on E: EDbError do Show(E) end;
  try WriteLn('  Double ', FloatToStr(V.AsDouble)) except on E: EDbError do Show(E) end;
  try WriteLn('  string ', V.AsString) except on E: EDbError do Show(E) end;
  try
    Bytes := V.AsBytes;
    WriteLn('  TBytes ', TDbValue.FromBlob(Bytes).ToString);
  except
    on E: EDbError do Show(E);
  end;
  try WriteLn('  Boolean ', V.AsBoolean) except on E: EDbError do Show(E) end;
  try WriteLn('  Currency ', TValue.From<Currency>(V.AsCurrency).ToString)
    except on E: EDbError do Show(E) end;
  try WriteLn('  TDateTime ', FormatDateTime('yyyy-mm-dd hh:nn:ss.zzz', V.AsDateTime))
    except on E: EDbError do Show(E) end;
  try WriteLn('  TInstant ', V.AsInstant.ToString) except on E: EDbError do Show(E) end;
end;

procedure Reading;
begin
  WriteLn('reading:');
  ReadAll(TDbValue.Null);
  ReadAll(TDbValue.FromInt64(1));
  ReadAll(TDbValue.FromInt64(922337203685478));
  ReadAll(TDbValue.FromDouble(2.5));
  ReadAll(TDbValue.FromText('héllo'));
  ReadAll(TDbValue.FromText('-922337203685477.5808'));
  ReadAll(TDbValue.FromText('1.23456'));
  // Unlike a JSON number, the integer part may have leading zeros
  ReadAll(TDbValue.FromText('007.5'));
  ReadAll(TDbValue.FromText('2026-11-01 12:04:05.123'));
  ReadAll(TDbValue.FromText('2026-11-01T12:04:05'));
  ReadAll(TDbValue.FromText('2026-11-01T12:04:05+09:00'));
  ReadAll(TDbValue.FromBlob([0, 255]));
  // A long text is cut in the message
  try
    TDbValue.FromText(StringOfChar('a', 120)).AsInt64;
  except
    on E: EDbError do Show(E);
  end;
end;

var
  Db: TDatabase;
  Rows: TDbRows;
  R: TDbExecResult;
begin
  Arguments;
  Reading;

  WriteLn('open by name:');
  try
    TDatabase.Open('fake', 'memory');
  except
    on E: EDbError do Show(E);
  end;
  TDbDrivers.Register('fake', TFakeDriver.Create);
  try
    TDbDrivers.Register('FAKE', TFakeDriver.Create);
  except
    on E: EDbError do Show(E);
  end;
  // Open does not connect: the first call does
  Db := TDatabase.Open('Fake', 'memory');
  WriteLn('  opened');
  WriteLn('  ', Db.Driver.QuoteIdentifier('my "table"'));

  WriteLn('exec:');
  R := Db.Exec('insert into t values (?, ?, ?, ?)', [1, 'Alice', 1.5, TDbValue.Null]);
  WriteLn('  rows affected ', R.RowsAffected, ', last insert id ', R.LastInsertId);
  R := Db.Exec('insert into t values (:id, :name, :score, :note)',
    TDbArgs.Create.Add('id', 2).Add('name', 'Bob').Add('score', TDbValue.FromDouble(3))
      .Add('note', 'late'));
  WriteLn('  rows affected ', R.RowsAffected, ', last insert id ', R.LastInsertId);
  // The number of arguments is checked before anything runs
  try
    Db.Exec('insert into t values (?, ?)', [1]);
  except
    on E: EDbError do Show(E);
  end;
  try
    Db.Exec('insert into t values (?)', TDbArgs.Create.Add('a', 1).Add('b', 2));
  except
    on E: EDbError do Show(E);
  end;
  try
    Db.Exec('insert into t values (?)', [TColor.Red, TPoint(Default(TPoint))]);
  except
    on E: EDbError do Show(E);
  end;

  WriteLn('query:');
  Rows := Db.Query('select id, Name, score, note from t');
  WriteLn('  columns ', Rows.ColumnCount, ': ', Rows.ColumnName(0), ' ', Rows.ColumnName(1), ' ',
    Rows.ColumnName(2), ' ', Rows.ColumnName(3), '; index of NAME ', Rows.ColumnIndex('NAME'),
    ', of nothing ', Rows.ColumnIndex('nothing'));
  try
    Rows.GetInt64(0);
  except
    on E: EDbError do Show(E);
  end;
  while Rows.Next do
  begin
    WriteLn('  ', Rows.GetInt64(0), ' ', Rows.GetString('name'), ' ',
      FloatToStr(Rows.GetDouble('SCORE')), ' null: ', Rows.IsNull(3), ' ',
      Rows.GetValue('note').ToString);
    try
      WriteLn('  ', Rows.GetString(3));
    except
      on E: EDbError do Show(E);
    end;
    try
      Rows.GetString(0);
    except
      on E: EDbError do Show(E);
    end;
  end;
  try
    Rows.GetInt64(0);
  except
    on E: EDbError do Show(E);
  end;
  try
    Rows.GetInt64('nothing');
  except
    on E: EDbError do Show(E);
  end;
  try
    Rows.GetInt64(4);
  except
    on E: EDbError do Show(E);
  end;
  WriteLn('  next after the end: ', Rows.Next);

  WriteLn('the driver raises:');
  // Next raises: no current row after it
  Rows := Db.Query('select id, Name from t where failnext');
  Rows.Next;
  try
    Rows.Next;
  except
    on E: EDbConnectionError do Show(E);
  end;
  try
    Rows.GetInt64(0);
  except
    on E: EDbError do Show(E);
  end;
  Rows := nil;
  // ColumnName raises: the rows close once and the statement is reset once
  try
    Db.Query('select id, bad from t');
  except
    on E: EDbError do Show(E);
  end;

  WriteLn('close:');
  Db.Close;
  try
    Db.Exec('insert into t values ()');
  except
    on E: EDbError do Show(E);
  end;
  TDbDrivers.Unregister('fake');
  WriteLn('  found after unregister: ', TDbDrivers.Find('fake') <> nil);
end.
