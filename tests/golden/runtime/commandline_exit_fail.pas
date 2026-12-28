program CommandLineExitFail;

// Puy.CommandLine (docs/spec/stdlib/Puy.CommandLine/README.md 5.5): Fail writes the error to the
// standard error and ends the program with exit code 2, running the finally parts.
uses System.SysUtils, Puy.Serialization, Puy.CommandLine;

type
  TArgs = record
    [ValueName('BYTES')] Size: Integer;
  end;

begin
  try
    var Args := TCommandLine.Parse<TArgs>(['--size', '3']);
    if Odd(Args.Size) then
      TCommandLine.Fail(Args, 'Size', 'must be even');
    WriteLn('not reached');
  finally
    WriteLn('finally');
  end;
end.
