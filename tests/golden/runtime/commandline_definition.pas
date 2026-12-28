program CommandLineDefinition;

// Puy.CommandLine (docs/spec/stdlib/Puy.CommandLine/README.md 3.3): the mistakes in the type
// the arguments are read into raise ECommandLineDefinitionError before the arguments are read.
uses System.Math, System.SysUtils, System.Rtti, Puy.Serialization, Puy.CommandLine;

type
  TShortHelp = record
    [Short('h')] Host: string;
  end;

  TShortVersion = record
    [Short('V')] Verbose: Boolean;
  end;

  TLongHelp = record
    Help: Boolean;
  end;

  TSameShort = record
    [Short('p')] Port: Integer;
    [Short('p')] Path: string;
  end;

  TSameLong = record
    [ArgName('out')] Output: string;
    Out: string;
  end;

  TListNotLast = record
    [Positional] Files: TArray<string>;
    [Positional] Target: string;
  end;

  TFlagPositional = record
    [Positional] Force: Boolean;
  end;

  TShortPositional = record
    [Positional, Short('f')] FileName: string;
  end;

  TCountNotInteger = record
    [Count] Verbose: string;
  end;

  TEmptyArgName = record
    [ArgName('')] Name: string;
  end;

  TBytesMember = record
    Data: TBytes;
  end;

  TNestedArray = record
    Grid: TArray<TArray<Integer>>;
  end;

  TAfterNotList = record
    [AfterDoubleDash] FileName: string;
  end;

  TAfterCount = record
    [AfterDoubleDash, Count] Verbose: Integer;
  end;

  TAfterPositional = record
    [Positional, AfterDoubleDash] Files: TArray<string>;
  end;

  TAfterShort = record
    [Short('f'), AfterDoubleDash] Files: TArray<string>;
  end;

  TAfterRequiredFlag = record
    [Required, AfterDoubleDash] HasFiles: Boolean;
  end;

  TAfterTwoLists = record
    [AfterDoubleDash] Files: TArray<string>;
    [AfterDoubleDash] HasFiles: Boolean;
    [AfterDoubleDash] Paths: TArray<string>;
  end;

  TAfterTwoFlags = record
    [AfterDoubleDash] HasFiles: Boolean;
    [AfterDoubleDash] Given: Boolean;
  end;

  TRangeText = record
    [Range(1)] Name: string;
  end;

  TRangeDate = record
    [Range(1)] At: TDateTime;
  end;

  TMyDate = type TDateTime;

  TRangeOwnDate = record
    [Range(1)] At: TArray<TMyDate>;
  end;

  TRangeNotNumber = record
    [Range(NaN, 1.5)] Ratio: Double;
  end;

  TRangeFlag = record
    [Range(0, 1)] Force: Boolean;
  end;

  TRangeRealBounds = record
    [Range(0.5, 1)] Port: Integer;
  end;

  TRangeEmpty = record
    [Range(2, 1)] Port: Integer;
  end;

  TRangeEmptyReal = record
    [Range(1.5, 0.5)] Ratio: TArray<Double>;
  end;

  TAfterSub = class;

  [SerialSubtypes(TAfterSub)]
  TAfterTop = class(TRefObject)
  public
    [AfterDoubleDash] Files: TArray<string>;
  end;

  TAfterSub = class(TAfterTop)
  public
    [AfterDoubleDash] More: TArray<string>;
  end;

  TOneCmd = class;
  TOneCommand = class;

  [SerialSubtypes(TOneCmd, TOneCommand)]
  TSameCommand = class abstract(TRefObject)
  end;

  TOneCmd = class(TSameCommand)
  end;

  TOneCommand = class(TSameCommand)
  end;

procedure Check<T>;
var
  V: T;
  Res: TCommandLineResult;
begin
  try
    if TCommandLine.TryParse<T>([], V, Res) then
      WriteLn('read ', TValue.From<T>(V).ToString, ' ', Res.ExitCode);
  except
    on E: ECommandLineDefinitionError do
      WriteLn(E.Message);
  end;
end;

begin
  Check<TShortHelp>;
  Check<TShortVersion>;
  Check<TLongHelp>;
  Check<TSameShort>;
  Check<TSameLong>;
  Check<TListNotLast>;
  Check<TFlagPositional>;
  Check<TShortPositional>;
  Check<TCountNotInteger>;
  Check<TEmptyArgName>;
  Check<TBytesMember>;
  Check<TNestedArray>;
  Check<TAfterNotList>;
  Check<TAfterCount>;
  Check<TAfterPositional>;
  Check<TAfterShort>;
  Check<TAfterRequiredFlag>;
  Check<TAfterTwoLists>;
  Check<TAfterTwoFlags>;
  Check<TAfterTop>;
  Check<TSameCommand>;
  Check<TRangeText>;
  Check<TRangeDate>;
  Check<TRangeNotNumber>;
  Check<TRangeFlag>;
  Check<TRangeRealBounds>;
  Check<TRangeEmpty>;
  Check<TRangeEmptyReal>;
  Check<Integer>;
  // A type made from TDateTime is told from a real one only when a value is read
  try
    var Dated: TRangeOwnDate;
    var Res: TCommandLineResult;
    WriteLn(TCommandLine.TryParse<TRangeOwnDate>(['--at', '2026-01-01'], Dated, Res));
  except
    on E: ECommandLineDefinitionError do
      WriteLn('read: ', E.Message);
  end;
  try
    WriteLn(TCommandLine.Help<TSameShort>);
  except
    on E: ECommandLineDefinitionError do
      WriteLn('Help: ', E.Message);
  end;
end.
