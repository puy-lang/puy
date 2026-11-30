// puy-test: native-only, test-child
program ProcessStdioChild;

// TStdio.FromChild moves the standard output pipe of one child to the standard input of the
// next (A | B | C): the parent no longer holds it, and it can be moved only once.
uses
  System.Classes, System.SysUtils, Puy.Process;

begin
  var ProgramName := GetEnvironmentVariable('PUY_TEST_CHILD');
  var A := TCommand.Create(ProgramName).Args(['out=one', 'out=two']).Stdout(TStdio.Pipe).Spawn;
  var B := TCommand.Create(ProgramName).Arg('cat').Stdin(TStdio.FromChild(A))
    .Stdout(TStdio.Pipe).Spawn;
  WriteLn(A.Stdout = nil, ' ', B.Stdin = nil);
  var C := TCommand.Create(ProgramName).Arg('cat').Stdin(TStdio.FromChild(B))
    .Stdout(TStdio.Pipe).Spawn;
  Write(TStreamReader.Create(C.Stdout).ReadToEnd);
  WriteLn(A.Wait.Success, ' ', B.Wait.Success, ' ', C.Wait.Success);

  // Output works with a moved pipe as its standard input.
  A := TCommand.Create(ProgramName).Arg('out=piped').Stdout(TStdio.Pipe).Spawn;
  Write(TCommand.Create(ProgramName).Arg('cat').Stdin(TStdio.FromChild(A)).Output.StdoutText);
  A.Wait;

  try
    TCommand.Create(ProgramName).Arg('cat').Stdin(TStdio.FromChild(A)).Spawn;
  except
    on E: EInvalidOperation do WriteLn(E.ClassName, ': ', E.Message);
  end;
  var NoPipe := TCommand.Create(ProgramName).Stdout(TStdio.Null).Spawn;
  try
    TCommand.Create(ProgramName).Arg('cat').Stdin(TStdio.FromChild(NoPipe)).Spawn;
  except
    on E: EInvalidOperation do WriteLn(E.ClassName, ': ', E.Message);
  end;
  NoPipe.Wait;
end.
