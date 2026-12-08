// puy-test: native-only, test-child
program PipeBrokenWhileSpawning;

// A write after closing the reader of a TPipe.Create pair is a broken pipe even while another
// task starts children, which hold a copy of the reader until they exec (M5-259).
uses
  System.SysUtils, Puy.IO.Pipes, Puy.Process, Puy.Tasks;

begin
  var Stop := False;
  var Spawner := TTask.Future(
    procedure
    begin
      var Command := TCommand.Create(GetEnvironmentVariable('PUY_TEST_CHILD')).Arg('exit=0');
      while not Stop do
        Command.Spawn.Wait;
    end);
  var Data: TBytes;
  SetLength(Data, 1);
  var Written := 0;
  var Broken := 0;
  for var I := 1 to 2000 do
  begin
    var Reader: TPipeReader;
    var Writer: TPipeWriter;
    TPipe.Create(Reader, Writer);
    Reader.Close;
    try
      Writer.Write(Data, 1);
      Inc(Written);
    except
      on E: EInOutError do
        if E.ErrorKind = TIOErrorKind.ekBrokenPipe then
          Inc(Broken);
    end;
    Writer.Close;
    TTask.Yield;
  end;
  Stop := True;
  Spawner.Wait;
  WriteLn('written: ', Written, ', broken: ', Broken);
end.
