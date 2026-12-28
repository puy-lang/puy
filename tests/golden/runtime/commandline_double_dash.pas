program CommandLineDoubleDash;

// Puy.CommandLine (docs/spec/stdlib/Puy.CommandLine/README.md 3.5): [AfterDoubleDash] takes the
// arguments after `--` apart from the other positional arguments, and tells whether `--` was
// given; types without it read them as the other positional arguments.
uses System.SysUtils, System.Generics.Collections, Puy.Serialization, Puy.CommandLine;

type
  // The repeated positional argument is the last of those before `--`; the member after `--`
  // may be declared first
  TArgs = record
    [AfterDoubleDash, Help('Files to restore.')] Files: TArray<string>;
    [AfterDoubleDash] HasFiles: Boolean;
    [Positional] Revs: TArray<string>;
    [Short('f')] Force: Boolean;
  end;

  // Without a list the arguments after `--` stay with the others
  TGivenOnly = record
    [Positional] Names: TArray<string>;
    [AfterDoubleDash] Given: Boolean;
  end;

  TListOnly = record
    [Positional] Name: string;
    [AfterDoubleDash, Required, ValueName('N')] Numbers: TArray<Integer>;
  end;

  TPlain = record
    [Positional] Name: string;
    [Positional] Rest: TArray<string>;
  end;

  TDefaults = class(TRefObject)
  public
    [AfterDoubleDash] Files: TArray<string>;
    constructor Create;
  end;

  // Whether `--` was given does not depend on the value the member had
  TGivenDefault = class(TRefObject)
  public
    [Positional] Name: string;
    [AfterDoubleDash] Given: Boolean;
    constructor Create;
  end;

  // The members of the ancestor take the arguments after `--` of each subcommand
  TRunCmd = class;

  [SerialSubtypes(TRunCmd)]
  TBase = class(TRefObject)
  public
    [AfterDoubleDash] Extra: TArray<string>;
    [AfterDoubleDash] HasExtra: Boolean;
  end;

  TRunCmd = class(TBase)
  public
    [Positional] Name: string;
  end;

  TCheckoutCmd = class;
  TStatusCmd = class;

  [SerialSubtypes(TCheckoutCmd, TStatusCmd)]
  TCmd = class abstract(TRefObject)
  public
    [Short('q')] Quiet: Boolean;
  end;

  TCheckoutCmd = class(TCmd)
  public
    [Positional] Rev: string;
    [AfterDoubleDash] Files: TList<string>;
    [AfterDoubleDash] HasFiles: Boolean;
    destructor Destroy; override;
  end;

  TStatusCmd = class(TCmd)
  public
    [Positional] Paths: TArray<string>;
  end;

constructor TDefaults.Create;
begin
  inherited Create;
  Files := ['a', 'b'];
end;

constructor TGivenDefault.Create;
begin
  inherited Create;
  Given := True;
end;

destructor TCheckoutCmd.Destroy;
begin
  Files.Free;
  inherited;
end;

function Joined(const A: TArray<string>): string;
begin
  Result := '[' + string.Join('|', A) + ']';
end;

procedure Show(const Args: TArray<string>);
var
  V: TArgs;
  Res: TCommandLineResult;
begin
  Write(Joined(Args), ' -> ');
  if TCommandLine.TryParse<TArgs>(Args, V, Res) then
    WriteLn(Joined(V.Revs), ' ', Joined(V.Files), ' ', V.HasFiles, ' force=', V.Force)
  else
    Write(Res.Text);
end;

procedure ShowGiven(const Args: TArray<string>);
var
  V: TGivenOnly;
  Res: TCommandLineResult;
begin
  Write(Joined(Args), ' -> ');
  if TCommandLine.TryParse<TGivenOnly>(Args, V, Res) then
    WriteLn(Joined(V.Names), ' ', V.Given)
  else
    Write(Res.Text);
end;

procedure ShowList(const Args: TArray<string>);
var
  V: TListOnly;
  Res: TCommandLineResult;
begin
  Write(Joined(Args), ' -> ');
  if TCommandLine.TryParse<TListOnly>(Args, V, Res) then
  begin
    Write(V.Name);
    for var N in V.Numbers do
      Write(' ', N);
    WriteLn;
  end
  else
  begin
    WriteLn;
    for var E in Res.Errors do
      WriteLn('  ', E.Path, ': ', E.Message);
  end;
end;

procedure ShowPlain(const Args: TArray<string>);
var
  V: TPlain;
  Res: TCommandLineResult;
begin
  Write(Joined(Args), ' -> ');
  if TCommandLine.TryParse<TPlain>(Args, V, Res) then
    WriteLn(V.Name, ' ', Joined(V.Rest))
  else
    Write(Res.Text);
end;

procedure ShowDefaults(const Args: TArray<string>);
var
  V: TDefaults;
  Res: TCommandLineResult;
begin
  Write(Joined(Args), ' -> ');
  if TCommandLine.TryParse<TDefaults>(Args, V, Res) then
    WriteLn(Joined(V.Files))
  else
    Write(Res.Text);
end;

procedure ShowGivenDefault(const Args: TArray<string>);
var
  V: TGivenDefault;
  Res: TCommandLineResult;
begin
  Write(Joined(Args), ' -> ');
  if TCommandLine.TryParse<TGivenDefault>(Args, V, Res) then
    WriteLn(V.Name, ' ', V.Given)
  else
    Write(Res.Text);
end;

procedure ShowBase(const Args: TArray<string>);
var
  V: TBase;
  Res: TCommandLineResult;
begin
  Write(Joined(Args), ' -> ');
  if TCommandLine.TryParse<TBase>(Args, V, Res) then
    WriteLn(V is TRunCmd, ' ', Joined(V.Extra), ' ', V.HasExtra)
  else
    Write(Res.Text);
end;

procedure ShowCmd(const Args: TArray<string>);
var
  C: TCmd;
  Res: TCommandLineResult;
begin
  Write(Joined(Args), ' -> ');
  if not TCommandLine.TryParse<TCmd>(Args, C, Res) then
    Write(Res.Text)
  else if C is TCheckoutCmd then
  begin
    var Files: TArray<string> := nil;
    if TCheckoutCmd(C).Files <> nil then
      Files := TCheckoutCmd(C).Files.ToArray;
    WriteLn(
      'checkout ', TCheckoutCmd(C).Rev, ' ', Joined(Files), ' ', TCheckoutCmd(C).HasFiles,
      ' quiet=', C.Quiet
    );
  end
  else
    WriteLn('status ', Joined(TStatusCmd(C).Paths));
end;

begin
  Show([]);
  Show(['main']);
  Show(['main', '--']);
  Show(['main', '--', 'file']);
  Show(['--', 'file']);
  // Everything after the first `--` is an argument, options and a second `--` too
  Show(['a', 'b', '-f', '--', '-f', '--', '--help']);
  ShowGiven(['a', 'b']);
  ShowGiven(['a', '--', '-b']);
  ShowList(['a', '--', '1', '-2']);
  // The name of the member is not an option, and the arguments before `--` do not go to it
  ShowList(['a', 'b', '--numbers', '--', '1', 'x']);
  ShowList(['a', '--']);
  ShowPlain(['a', '--', 'b', '-c']);
  // No argument after `--`: the value the member had stays
  ShowDefaults(['--']);
  ShowDefaults(['--', 'c']);
  ShowGivenDefault(['x']);
  ShowGivenDefault(['x', '--']);
  ShowBase(['--']);
  ShowBase(['run', 'x', '--', 'a']);
  ShowBase(['run', 'x']);
  ShowCmd(['checkout', 'main', '--', 'a', 'b']);
  ShowCmd(['checkout', 'main', '-q', '--']);
  ShowCmd(['checkout', 'main']);
  ShowCmd(['status', '--', 'a']);
  // The subcommand is the first positional argument, after `--` too
  ShowCmd(['--', 'checkout', 'a']);
  Show(['--help']);
  ShowDefaults(['--help']);
  ShowCmd(['checkout', '--help']);
  ShowCmd(['--help']);
  WriteLn(TCommandLine.Help<TListOnly>);
  WriteLn(TCommandLine.Help<TGivenOnly>);
end.
