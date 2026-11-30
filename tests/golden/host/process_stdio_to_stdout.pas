// puy-test: native-only, test-child
program ProcessStdioToStdout;

// TStdio.ToStdout sends the standard error where the standard output goes (2>&1): into the
// same pipe, the pipe that Output collects, or the same file.
uses
  System.Classes, System.SysUtils, Puy.Process;

begin
  var ProgramName := GetEnvironmentVariable('PUY_TEST_CHILD');
  var Child := TCommand.Create(ProgramName).Args(['err=e1', 'out=o1', 'err=e2'])
    .Stdout(TStdio.Pipe).Stderr(TStdio.ToStdout).Spawn;
  WriteLn(Child.Stderr = nil);
  Write(TStreamReader.Create(Child.Stdout).ReadToEnd);
  WriteLn(Child.Wait.Success);

  var Output := TCommand.Create(ProgramName).Args(['err=e3', 'out=o3', 'exit=2'])
    .Stderr(TStdio.ToStdout).Output(False);
  Write(Output.StdoutText);
  WriteLn(Length(Output.Stderr), ' ', Output.Status.ToString);
  try
    TCommand.Create(ProgramName).Args(['err=e4', 'exit=1']).Stderr(TStdio.ToStdout).Output;
  except
    on E: ECommandFailed do WriteLn(E.ClassName, ' [', E.Stderr, ']');
  end;

  var Path := GetEnvironmentVariable('PUY_TEST_TMP') + PathDelim + 'process_stdio_to_stdout.txt';
  WriteLn(TCommand.Create(ProgramName).Args(['out=o5', 'err=e5'])
    .Stdout(TStdio.FromFile(Path)).Stderr(TStdio.ToStdout).Status.Success);
  Write(TCommand.Create(ProgramName).Arg('cat').Stdin(TStdio.FromFile(Path)).Output.StdoutText);
end.
