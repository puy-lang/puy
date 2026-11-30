// puy-test: native-only, test-child
program ProcessStdioStream;

// TStdio.FromStream hands a pipe end over to the child and closes it in the parent: bytes
// written before the spawn reach the child, and the parent's reader sees the end of the stream
// once the child exits, because the parent no longer holds the write end.
uses
  System.Classes, System.SysUtils, Puy.IO.Pipes, Puy.Process;

begin
  var ProgramName := GetEnvironmentVariable('PUY_TEST_CHILD');
  var InReader: TPipeReader;
  var InWriter: TPipeWriter;
  TPipe.Create(InReader, InWriter);
  var OutReader: TPipeReader;
  var OutWriter: TPipeWriter;
  TPipe.Create(OutReader, OutWriter);
  InWriter.WriteText('before ');
  var Child := TCommand.Create(ProgramName).Arg('cat').Stdin(TStdio.FromStream(InReader))
    .Stdout(TStdio.FromStream(OutWriter)).Spawn;
  WriteLn(Child.Stdin = nil, ' ', Child.Stdout = nil);
  try
    TStreamReader.Create(InReader).ReadToEnd;
  except
    on E: EStreamError do WriteLn(E.ClassName, ': ', E.Message);
  end;
  try
    OutWriter.WriteText('x');
  except
    on E: EStreamError do WriteLn(E.ClassName, ': ', E.Message);
  end;
  InWriter.WriteText('after');
  InWriter.Close;
  WriteLn(TStreamReader.Create(OutReader).ReadToEnd);
  WriteLn(Child.Wait.Success);
end.
