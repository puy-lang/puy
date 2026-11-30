// puy-test: native-only, test-child
program ProcessPipes;

// Each spawn owns fresh pipe ends, including independent output and error streams.
uses
  System.Classes, System.SysUtils, Puy.IO.Pipes, Puy.Process;

begin
  var ProgramName := GetEnvironmentVariable('PUY_TEST_CHILD');
  var Command := TCommand.Create(ProgramName).Args(['cat', 'err=oops'])
    .Stdin(TStdio.Pipe).Stdout(TStdio.Pipe).Stderr(TStdio.Pipe);
  var First := Command.Spawn;
  var Second := Command.Spawn;
  WriteLn(First.Stdin is TPipeWriter, ' ', First.Stdout is TPipeReader, ' ', First.Stderr is TPipeReader);
  WriteLn(First.Stdout = First.Stdout, ' ', First.Stdout <> Second.Stdout);
  First.Stdin.WriteText('hello');
  First.Stdin.Close;
  Second.Stdin.WriteText('again');
  Second.Stdin.Close;
  WriteLn(TStreamReader.Create(First.Stdout).ReadToEnd);
  WriteLn(TStreamReader.Create(Second.Stdout).ReadToEnd);
  Write(TStreamReader.Create(First.Stderr).ReadToEnd);
  Write(TStreamReader.Create(Second.Stderr).ReadToEnd);
  WriteLn(First.Wait.Success, ' ', Second.Wait.Success);

  var Child := TCommand.Create(ProgramName).Arg('cat').Stdin(TStdio.Null).Stdout(TStdio.Pipe).Spawn;
  WriteLn(Child.Stdin = nil, ' ', Child.Stderr = nil, ' ', TStreamReader.Create(Child.Stdout).ReadToEnd = '');
  WriteLn(Child.Wait.Success);
  Child := TCommand.Create(ProgramName).Spawn;
  WriteLn(Child.Stdin = nil, ' ', Child.Stdout = nil, ' ', Child.Stderr = nil);
  WriteLn(Child.Wait.Success);
end.
