program CommandLineCountUnsigned;

// Puy.CommandLine (docs/spec/stdlib/Puy.CommandLine/README.md 3.1): [Count] on a member of UInt64
// is the number of times it was given, as on the other integer types.
uses System.SysUtils, Puy.Serialization, Puy.CommandLine;

type
  TArgs = record
    [Short('v'), Count] Verbose: UInt64;
  end;

procedure Show(const Args: TArray<string>);
var
  A: TArgs;
  Res: TCommandLineResult;
begin
  if TCommandLine.TryParse<TArgs>(Args, A, Res) then
    WriteLn(A.Verbose)
  else
    Write(Res.Text);
end;

begin
  Show([]);
  Show(['-v']);
  Show(['-vv', '--verbose']);
end.
