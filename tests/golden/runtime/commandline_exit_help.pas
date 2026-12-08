program CommandLineExitHelp;

// Puy.CommandLine (docs/spec/stdlib/Puy.CommandLine/README.md 5): Parse reads ParamStr, writes
// the help to the standard output and ends the program with exit code 0; the finally blocks
// run.
uses System.SysUtils, Puy.Serialization, Puy.CommandLine;

type
  [Help('Serve files over HTTP.')]
  [Version('1.2.0')]
  TArgs = class
  public
    [Positional, Help('Directory to serve.')]
    Root: string;
    [Short('p'), Help('Port to listen on.')]
    Port: Integer;
    [Short('v'), Count, Help('More output (repeatable).')]
    Verbose: Integer;
    [Help('Extra header (repeatable).'), ValueName('NAME=VALUE')]
    Header: TArray<string>;
    NoCache: Boolean;
    constructor Create;
  end;

constructor TArgs.Create;
begin
  Root := '.';
  Port := 8080;
end;

begin
  try
    var Args := TCommandLine.Parse<TArgs>;
    WriteLn('not reached ', Args.Port);
    Args.Free;
  finally
    WriteLn('finally');
  end;
end.
