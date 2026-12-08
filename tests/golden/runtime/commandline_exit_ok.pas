program CommandLineExitOk;

// Puy.CommandLine (docs/spec/stdlib/Puy.CommandLine/README.md 5): Parse reads ParamStr(1) to
// ParamStr(ParamCount) and returns the value when they are read.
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
    WriteLn(Args.Root, ' ', Args.Port, ' ', Args.Verbose, ' ', Length(Args.Header), ' ', Args.NoCache);
    Args.Free;
  finally
    WriteLn('finally');
  end;
end.
