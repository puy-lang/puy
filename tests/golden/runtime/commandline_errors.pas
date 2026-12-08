program CommandLineErrors;

// Puy.CommandLine (docs/spec/stdlib/Puy.CommandLine/README.md 5): TryParse collects every
// error (unknown names with a suggestion, missing and repeated values, values of the wrong
// type, required arguments), and the help and the version win over the errors.
uses System.SysUtils, Puy.Serialization, Puy.CommandLine;

type
  TColor = (Red, Green, Blue);

  [Version('0.3.1')]
  TArgs = record
    [Positional, Required] Source: string;
    [Short('p')] Port: Word;
    [Required] Name: string;
    Color: TColor;
    Ratio: Single;
    Price: Currency;
    Initial: Char;
    At: TDateTime;
    Span: TTimeSpan;
    [Short('v'), Count] Verbose: Byte;
    Dry: Boolean;
    Items: TArray<Integer>;
  end;

procedure Show(const Args: TArray<string>);
var
  A: TArgs;
  Res: TCommandLineResult;
begin
  WriteLn('== ', string.Join(' ', Args));
  if TCommandLine.TryParse<TArgs>(Args, A, Res) then
  begin
    WriteLn('ok ', A.Source, ' ', A.Port, ' ', A.Name);
    Exit;
  end;
  WriteLn('outcome=', Ord(Res.Outcome), ' exit=', Res.ExitCode);
  for var E in Res.Errors do
    WriteLn('[', E.Path, '] ', Ord(E.Kind), ' ', E.Message);
  Write(Res.Text);
end;

begin
  Show(['src', '--name', 'n']);
  Show([]);
  Show(['src', '--name', 'n', '--prot', '80', '--nmae=x', '-x', '--zzzzzz']);
  Show(['src', '--name']);
  Show(['src', '--name', 'n', '--port', '--dry']);
  Show(['src', '--name', 'a', '--name', 'b', '--name', 'c', 'extra', 'more']);
  Show(['src', '--name', 'n', '-p', '70000', '--color', 'purple', '--ratio', '1e400',
    '--price', '0.12345', '--initial', 'ab', '--at', '2026-13-01', '--span', 'P1Y',
    '--dry=yes', '--items', '1', '--items', 'x', '--verbose=2']);
  Show(['src', '--name', 'n', '--port', '8.5', '--price', 'cheap', '--ratio', 'x']);
  Show(['src', '--name', 'n', '--price', '922337203685477.5808']);
  Show(['src', '--name', 'n', '--price', '1e2']);
  // A count is checked against the range of its type
  var Many: TArray<string> := ['src', '--name', 'n'];
  for var I := 1 to 256 do
    Many := Many + ['-v'];
  Show(Many);
  // The help and the version win over the errors
  Show(['--bad', '--help', '--port', 'x']);
  Show(['--bad', '-V']);
  Show(['--version', '-h']);
  Show(['--', '--help']);
  Show(['src', '--name', 'n', '--ratio=007']);
  Show(['src', '--name', 'n', '--price=007']);
  Show(['src', '--name', 'n', '--price=-01.5']);
end.
