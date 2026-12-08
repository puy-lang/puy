program CommandLineSubcommands;

// Puy.CommandLine (docs/spec/stdlib/Puy.CommandLine/README.md 7): the classes of
// [SerialSubtypes] as subcommands, the options of the base class before and after the
// subcommand, the help of the top level and of a subcommand, and a top-level class that is not
// abstract taking no subcommand.
uses System.SysUtils, Puy.Serialization, Puy.CommandLine;

type
  TAddCmd = class;
  TRemoveCommand = class;
  TListFiles = class;

  [SerialSubtypes(TAddCmd, TRemoveCommand, TListFiles), Help('Manage the files.')]
  TCmd = class abstract(TRefObject)
  public
    [Short('q'), Help('Print less.')] Quiet: Boolean;
  end;

  [Help('Add a file.')]
  TAddCmd = class(TCmd)
  public
    [Positional, Required] Path: string;
    Force: Boolean;
  end;

  [Help('Remove a file.')]
  TRemoveCommand = class(TCmd)
  public
    [Positional, Required] Path: string;
  end;

  [SerialTypeName('ls')]
  TListFiles = class(TCmd)
  public
    Long: Boolean;
  end;

  TStatusCmd = class;
  TagCmd = class;

  [SerialSubtypes(TStatusCmd, TagCmd)]
  TTool = class(TRefObject)
  public
    Verbose: Boolean;
  end;

  TStatusCmd = class(TTool)
  public
    Short: Boolean;
  end;

  // Not a T of a type name: the subcommand is tag
  TagCmd = class(TTool)
  end;

procedure Show(const Args: TArray<string>);
var
  C: TCmd;
  Res: TCommandLineResult;
begin
  WriteLn('== ', string.Join(' ', Args));
  if not TCommandLine.TryParse<TCmd>(Args, C, Res) then
  begin
    Write(Res.Text);
    Exit;
  end;
  if C is TAddCmd then
    WriteLn('add ', TAddCmd(C).Path, ' force=', TAddCmd(C).Force, ' quiet=', C.Quiet)
  else if C is TRemoveCommand then
    WriteLn('remove ', TRemoveCommand(C).Path, ' quiet=', C.Quiet)
  else if C is TListFiles then
    WriteLn('ls long=', TListFiles(C).Long, ' quiet=', C.Quiet);
end;

procedure ShowTool(const Args: TArray<string>);
var
  T: TTool;
  Res: TCommandLineResult;
begin
  WriteLn('== ', string.Join(' ', Args));
  if not TCommandLine.TryParse<TTool>(Args, T, Res) then
  begin
    Write(Res.Text);
    Exit;
  end;
  WriteLn(T.ClassName, ' verbose=', T.Verbose);
end;

begin
  Show(['--help']);
  Show(['add', 'a.txt']);
  Show(['-q', 'add', '--force', 'b.txt']);
  Show(['remove', 'c.txt', '--quiet']);
  Show(['ls', '--long']);
  Show(['add', '--help']);
  Show(['ls', '-h']);
  Show([]);
  Show(['-q']);
  Show(['rm', 'x']);
  Show(['--force', 'add', 'x']);
  Show(['add']);
  Show(['remove', 'x', '--long']);
  ShowTool([]);
  ShowTool(['--verbose', 'status', '--short']);
  ShowTool(['tag']);
  ShowTool(['-h']);
end.
