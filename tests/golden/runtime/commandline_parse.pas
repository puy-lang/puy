program CommandLineParse;

// Puy.CommandLine (docs/spec/stdlib/Puy.CommandLine/README.md 2, 4): the GNU-style arguments
// (long and short names, values after `=` or in the next argument, short flags written
// together, `--`, `-` and negative numbers as values) and the types of the members.
uses System.SysUtils, System.Generics.Collections, Puy.Serialization, Puy.CommandLine;

type
  TLevel = (Low, Medium, High);

  TArgs = class
  public
    [Positional] Input: string;
    [Positional] Rest: TArray<string>;
    [Short('n')] Count: Int64;
    Big: UInt64;
    [Short('r')] Ratio: Double;
    Price: Currency;
    Letter: Char;
    Level: TLevel;
    At: TDateTime;
    When: TInstant;
    Span: TTimeSpan;
    Limit: Nullable<Integer>;
    [Short('t')] Tag: TList<string>;
    [Short('a')] All: Boolean;
    [Short('b')] Brief: Boolean;
    [Short('v'), Count] Verbose: Integer;
    [ArgName('out-dir')] OutputDirectory: string;
    [SerialName('MaxDepth')] Depth: Integer;
    constructor Create;
    destructor Destroy; override;
  end;

  [SerialNaming(TSerialNaming.snSnakeCase)]
  TSnake = record
    LogLevel: string;
  end;

  TRec = record
    Name: string;
    Size: Integer;
  end;

constructor TArgs.Create;
begin
  Tag := TList<string>.Create;
  Input := 'none';
end;

destructor TArgs.Destroy;
begin
  Tag.Free;
  inherited;
end;

procedure Show(const Args: TArray<string>);
var
  A: TArgs;
  Res: TCommandLineResult;
begin
  if not TCommandLine.TryParse<TArgs>(Args, A, Res) then
  begin
    Write(Res.Text);
    Exit;
  end;
  try
    Write('input=', A.Input, ' rest=[', string.Join(',', A.Rest), '] count=', A.Count,
      ' big=', A.Big, ' ratio=', FloatToStr(A.Ratio), ' price=', A.Price:0:4);
    WriteLn(' letter=', Ord(A.Letter), ' level=', Ord(A.Level), ' tags=[',
      string.Join(',', A.Tag.ToArray), '] all=', A.All, ' brief=', A.Brief, ' verbose=',
      A.Verbose, ' out=', A.OutputDirectory, ' depth=', A.Depth);
    if A.At <> 0 then
      WriteLn('  at=', TSerialRules.DateTimeToString(A.At));
    if A.When <> Default(TInstant) then
      WriteLn('  when=', A.When.ToString);
    if A.Span <> Default(TTimeSpan) then
      WriteLn('  span=', TSerialRules.TimeSpanToString(A.Span));
    if A.Limit.HasValue then
      WriteLn('  limit=', A.Limit.Value);
  finally
    A.Free;
  end;
end;

var
  S: TSnake;
  R: TRec;
  Initial: TRec;
  Res: TCommandLineResult;
begin
  Show([]);
  Show(['in.txt', 'x', 'y', '--count', '5', '--big=18446744073709551615', '-r', '0.25',
    '--price', '12.5']);
  Show(['-n7', '-r-1.5', '--big', '0', '--letter', 'Z', '--level', 'medium']);
  Show(['--count=-3', '--level=HIGH', '--letter=-']);
  Show(['-ab', '-vvv', '-v', '--verbose', '-vt', 'one', '--tag=two', '-tthree']);
  Show(['--out-dir', '/tmp', '--MaxDepth', '4', '--all=false', '--brief=TRUE']);
  Show(['--', '-x', '--count']);
  Show(['-', '--count', '-1']);
  // Currency is made from the decimal digits, without the rounding of a Double
  Show(['--price', '100000000000000.0001']);
  Show(['--price', '-922337203685476.9999']);
  Show(['--price', '7.5']);
  Show(['--price', '922337203685477.5807']);
  Show(['--price', '-922337203685477.5808']);
  Show(['--at', '2026-12-02T10:30', '--when', '2026-12-02T01:02:03+09:00', '--span',
    'P1DT2H', '--limit', '0']);

  // A [SerialNaming] on the type changes the names on the command line too
  if TCommandLine.TryParse<TSnake>(['--log_level', 'debug'], S, Res) then
    WriteLn('log_level=', S.LogLevel);

  // A record starts from Default(T), or from the value given
  if TCommandLine.TryParse<TRec>(['--size', '3'], R, Res) then
    WriteLn('name=[', R.Name, '] size=', R.Size);
  Initial.Name := 'start';
  Initial.Size := 10;
  if TCommandLine.TryParse<TRec>(['--name', 'given'], Initial, R, Res) then
    WriteLn('name=[', R.Name, '] size=', R.Size);
  R := TCommandLine.Parse<TRec>(['--size', '9'], Initial);
  WriteLn('name=[', R.Name, '] size=', R.Size);
end.
