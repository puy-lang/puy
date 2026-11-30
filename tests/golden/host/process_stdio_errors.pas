// puy-test: native-only, test-child
program ProcessStdioErrors;

// The checks of the TStdio values that need no I/O, and a stream handed over to a child that
// fails to start is closed all the same.
uses
  System.Classes, System.SysUtils, Puy.IO.Pipes, Puy.Process;

procedure Check(const Proc: TProc);
begin
  try
    Proc;
  except
    on E: Exception do WriteLn(E.ClassName, ': ', E.Message);
  end;
end;

begin
  var Reader: TPipeReader;
  var Writer: TPipeWriter;
  TPipe.Create(Reader, Writer);
  var Command := TCommand.Create('unused');
  Check(procedure begin TStdio.FromFile(''); end);
  Check(procedure begin TStdio.FromFile('a'#0'b'); end);
  Check(procedure begin TStdio.FromStream(nil); end);
  Check(procedure begin TStdio.FromChild(nil); end);
  Check(procedure begin Command.Stdin(TStdio.ToStdout); end);
  Check(procedure begin Command.Stdout(TStdio.ToStdout); end);
  Check(procedure begin Command.Stdin(TStdio.FromStream(Writer)); end);
  Check(procedure begin Command.Stdout(TStdio.FromStream(Reader)); end);
  Check(procedure begin Command.Stderr(TStdio.FromStream(Reader)); end);

  Check(procedure begin TCommand.Create('puy-no-such-program').Stdin(TStdio.FromStream(Reader)).Spawn; end);
  Check(procedure begin TStreamReader.Create(Reader).ReadToEnd; end);
end.
