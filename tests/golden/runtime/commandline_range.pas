program CommandLineRange;

// Puy.CommandLine (docs/spec/stdlib/Puy.CommandLine/README.md 3.6): [Range] rejects the values
// outside its bounds together with the other errors, looks only at the values given, and is
// shown by the help.
uses System.Generics.Collections, System.Math, System.SysUtils, Puy.Serialization, Puy.CommandLine;

type
  TArgs = record
    [Positional, Range(1, 5), Help('A positional.')] Level: Integer;
    // Not given, 0 stays though it is outside
    [Range(1), Help('At least one.')] Weeks: Integer;
    [Range(Low(Int64), 10)] Most: Int64;
    [Range(1, 100)] Small: Word;
    [Range(1, 10)] Big: UInt64;
    [Range(5)] BigMin: UInt64;
    [Range(-10, -5)] Below: Integer;
    [Range(0.0, 1.0), Help('A share.')] Ratio: Double;
    [Range(0.7)] Rough: Single;
    [Range(1, 2)] Whole: Double;
    [Range(0.5, 99.99)] Price: Currency;
    [Range(1)] Maybe: Nullable<Integer>;
    [Range(1, 3)] Items: TArray<Integer>;
    [Short('v'), Count, Range(0, 2)] Verbose: Integer;
    [Range(Low(Int64), High(Int64))] Any: Integer;
  end;

  // Not the date type of the same name
  TTime = type Double;

  TBase = class(TRefObject)
  private
    FPort: Integer;
  public
    [Range(NegInfinity, 1.5)] RealMost: Double;
    [Range(0.5, Infinity)] RealLeast: Double;
    [Range(1)] Lap: TTime;
    [Range(1, 1024)] property Port: Integer read FPort write FPort;
  end;

  // The members of an ancestor, a property, the elements of the collections and the arguments
  // after --
  TMore = class(TBase)
  public
    [Range(1)] List: TList<Integer>;
    [Range(2)] Unique: THashSet<Integer>;
    [Short('c'), Count, Range(0, 2)] Big: UInt64;
    [AfterDoubleDash, Range(3)] Rest: TArray<Integer>;
    destructor Destroy; override;
  end;

destructor TMore.Destroy;
begin
  List.Free;
  Unique.Free;
  inherited Destroy;
end;

procedure Show(const Args: TArray<string>);
var
  A: TArgs;
  Res: TCommandLineResult;
begin
  WriteLn('== ', string.Join(' ', Args));
  if TCommandLine.TryParse<TArgs>(Args, A, Res) then
    WriteLn('ok weeks=', A.Weeks)
  else
    for var E in Res.Errors do
      WriteLn('[', E.Path, '] ', Ord(E.Kind), ' ', E.Message);
end;

procedure ShowMore(const Args: TArray<string>);
var
  A: TMore;
  Res: TCommandLineResult;
begin
  WriteLn('== ', string.Join(' ', Args));
  if TCommandLine.TryParse<TMore>(Args, A, Res) then
    WriteLn('ok port=', A.Port, ' count=', A.Big)
  else
    for var E in Res.Errors do
      WriteLn('[', E.Path, '] ', Ord(E.Kind), ' ', E.Message);
end;

begin
  Show([]);
  // Both ends are in the range
  Show(['1', '--weeks', '1', '--most=10', '--small', '100', '--big', '10', '--big-min', '5',
    '--below=-5', '--ratio', '1', '--rough', '0.7', '--whole', '2', '--price', '99.99',
    '--maybe', '1', '--items', '1', '--items', '3', '-vv', '--any', '-7']);
  Show(['5', '--below=-10', '--ratio', '0', '--price', '0.5', '--whole', '1',
    '--big-min', '18446744073709551615', '--most=-9223372036854775808']);
  // Just outside, all collected with an unknown option and a value of the wrong type
  Show(['0', '--weeks', '0', '--most=11', '--small', '101', '--big', '0', '--big-min', '4',
    '--below=-11', '--ratio', '1.01', '--rough', '0.69', '--whole', '0.9', '--price', '0.49',
    '--maybe', '0', '--items', '2', '--items', '4', '--items', '0', '-vvv', '--nope',
    '--any', 'x']);
  Show(['6', '--below=-4', '--ratio=-0.1', '--whole', '2.1', '--price', '100',
    '--big', '18446744073709551615']);
  // One error a value: the range of the type is not told as well
  Show(['--small', '70000', '--rough', '-1e39', '--weeks', '9223372036854775808',
    '--big-min=-1']);
  Write(TCommandLine.Help<TArgs>);
  ShowMore(['--lap', '1', '--real-most', '1.5', '--real-least', '0.5', '--port', '1024', '--list', '1',
    '--unique', '2', '-cc', '--', '3']);
  ShowMore(['--lap', '0.9', '--real-most', '1.6', '--real-least', '0.4', '--port', '0', '--list', '0',
    '--unique', '1', '-ccc', '--', '3', '2']);
  Write(TCommandLine.Help<TMore>);
end.
