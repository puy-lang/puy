program CommandLineOwnErrors;

// Puy.CommandLine (docs/spec/stdlib/Puy.CommandLine/README.md 5.5): Error gives a mistake the
// program found the form of the errors of the arguments, with the usage of the subcommand the
// value is, whatever type it is passed as.
uses System.SysUtils, Puy.Serialization, Puy.CommandLine;

type
  TArgs = record
    [Positional, Required, ValueName('FILE')] Source: string;
    [Short('s'), ArgName('part-size'), ValueName('BYTES')] Size: Integer;
    [Short('v'), Count] Verbose: Integer;
    [SerialIgnore] Hidden: Integer;
    [AfterDoubleDash] Rest: TArray<string>;
    [AfterDoubleDash] HasRest: Boolean;
  end;

  TSplitCmd = class;
  TJoinCmd = class;

  [SerialSubtypes(TSplitCmd, TJoinCmd)]
  TCmd = class(TRefObject)
  public
    Quiet: Boolean;
  end;

  TSplitCmd = class(TCmd)
  public
    Size: Integer;
    function Check: TCommandLineResult;
  end;

  TJoinCmd = class(TCmd)
  public
    [Required] Output: string;
  end;

  TBase = class(TRefObject)
  public
    [ArgName('base-port')] Port: Integer;
    function Check: TCommandLineResult;
  end;

  TDerived = class(TBase)
  public
    [Required] Host: string;
  end;

  // Not in the list of TCmd
  TOtherCmd = class(TCmd)
  public
    [Required] Other: string;
  end;

function TSplitCmd.Check: TCommandLineResult;
begin
  Result := TCommandLine.Error(Self, 'Size', 'must be even');
end;

function TBase.Check: TCommandLineResult;
begin
  Result := TCommandLine.Error(Self, 'Port', 'is in use');
end;

procedure Show(const Res: TCommandLineResult);
begin
  WriteLn('outcome=', Ord(Res.Outcome), ' exit=', Res.ExitCode);
  for var E in Res.Errors do
    WriteLn('[', E.Path, '] ', Ord(E.Kind), ' ', E.Message);
  Write(Res.Text);
end;

procedure NoArgument(const Args: TArgs; const Member: string);
begin
  try
    Show(TCommandLine.Error(Args, Member, 'is wrong'));
  except
    on E: ECommandLineDefinitionError do
      WriteLn(E.Message);
  end;
end;

var
  Args: TArgs;
  Cmd: TCmd;
  Res: TCommandLineResult;

begin
  if not TCommandLine.TryParse<TArgs>(['in.txt', '-s', '3'], Args, Res) then
    WriteLn('not read');
  Show(TCommandLine.Error(Args, '--part-size cannot be used with --verbose'));
  // The declared name, in any case; not the name on the command line
  Show(TCommandLine.Error(Args, 'size', 'must be even'));
  Show(TCommandLine.Error(Args, 'Source', 'is a directory'));
  Show(TCommandLine.Error(Args, 'Verbose', 'is too much'));
  Show(TCommandLine.Error(Args, 'Rest', 'has a duplicate'));
  NoArgument(Args, 'part-size');
  NoArgument(Args, 'Hidden');
  NoArgument(Args, 'HasRest');
  NoArgument(Args, '');

  var Lines: TArray<TArray<string>> := [['split'], ['join', '--output', 'x'], []];
  for var Line in Lines do
  begin
    WriteLn('== ', string.Join(' ', Line));
    if not TCommandLine.TryParse<TCmd>(Line, Cmd, Res) then
      WriteLn('not read');
    Show(TCommandLine.Error(Cmd, 'Quiet', 'is not allowed here'));
    if Cmd is TSplitCmd then
      Show(TSplitCmd(Cmd).Check);
  end;

  // No subcommands: the class of the instance, not of the variable
  var Base: TBase := TDerived.Create;
  Show(Base.Check);

  Cmd := TOtherCmd.Create;
  Show(TCommandLine.Error(Cmd, 'Other', 'is unknown'));

  Cmd := nil;
  try
    Show(TCommandLine.Error(Cmd, 'is wrong'));
  except
    on E: EArgumentNilException do
      WriteLn(E.Message);
  end;
end.
