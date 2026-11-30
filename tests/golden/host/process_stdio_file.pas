// puy-test: native-only, test-child
program ProcessStdioFile;

// TStdio.FromFile: an output is created and truncated or appended to, an input is read, a file
// shared by both outputs gets both, and an input that does not exist fails the spawn.
uses
  System.Classes, System.SysUtils, Puy.Process;

begin
  var ProgramName := GetEnvironmentVariable('PUY_TEST_CHILD');
  var Path := GetEnvironmentVariable('PUY_TEST_TMP') + PathDelim + 'process_stdio_file.txt';
  WriteLn(TCommand.Create(ProgramName).Args(['out=stale', 'out=stale'])
    .Stdout(TStdio.FromFile(Path)).Status.Success);
  WriteLn(TCommand.Create(ProgramName).Arg('out=first')
    .Stdout(TStdio.FromFile(Path)).Status.Success);
  WriteLn(TCommand.Create(ProgramName).Args(['err=second', 'out=third'])
    .Stdout(TStdio.FromFile(Path, True)).Stderr(TStdio.FromFile(Path, True)).Status.Success);
  var Output := TCommand.Create(ProgramName).Arg('cat').Stdin(TStdio.FromFile(Path)).Output;
  Write(Output.StdoutText);

  // The same command opens the file again for each spawn.
  var Command := TCommand.Create(ProgramName).Arg('cat').Stdin(TStdio.FromFile(Path));
  WriteLn(Command.Output.StdoutText = Command.Output.StdoutText);

  try
    TCommand.Create(ProgramName).Stdin(TStdio.FromFile(Path + '-missing')).Spawn;
  except
    on E: EInOutError do
      WriteLn(E.ClassName, ' ', E.ErrorKind, ': ', StringReplace(StringReplace(E.Message, Path, '<path>', []), ProgramName, '<child>', []));
  end;
end.
