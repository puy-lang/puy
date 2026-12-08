program CommandLineDefinition;

// Puy.CommandLine (docs/spec/stdlib/Puy.CommandLine/README.md 3.3): the mistakes in the type
// the arguments are read into raise ECommandLineDefinitionError before the arguments are read.
uses System.SysUtils, System.Rtti, Puy.Serialization, Puy.CommandLine;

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
  Check<TSameCommand>;
  Check<Integer>;
  try
    WriteLn(TCommandLine.Help<TSameShort>);
  except
    on E: ECommandLineDefinitionError do
      WriteLn('Help: ', E.Message);
  end;
end.
