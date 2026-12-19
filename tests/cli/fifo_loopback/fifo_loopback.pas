program FifoLoopback;

// Exercise FIFOs made with mkfifo: a writer waits for a reader, a reader waits for the first
// bytes, the end comes once the writers close, and other files are refused.
uses
  System.SysUtils, System.Classes, System.IOUtils, Puy.IO, Puy.IO.Pipes, Puy.OS, Puy.Tasks;

function ReadRest(Stream: TIOStream): string;
begin
  Result := '';
  var Buffer: TBytes;
  SetLength(Buffer, 1024);
  var Count := Stream.Read(Buffer, Length(Buffer));
  while Count > 0 do
  begin
    Result := Result + TEncoding.UTF8.GetString(Buffer, 0, Count);
    Count := Stream.Read(Buffer, Length(Buffer));
  end;
end;

procedure CheckFails(const Operation: string; const Action: TProc);
begin
  try
    Action;
  except
    on E: ETimeoutError do
    begin
      WriteLn(Operation, ': timeout');
      Exit;
    end;
    on E: EInOutError do
    begin
      WriteLn(Operation, ': ', E.ErrorKind, ' ', E.Message.Substring(E.Message.LastIndexOf(':') + 2));
      Exit;
    end;
  end;
  raise Exception.Create(Operation + ' unexpectedly succeeded');
end;

begin
  Randomize;
  var Temp := '';
  var Created := False;
  for var Attempt := 1 to 10 do
  begin
    Temp := TPath.Combine(TPath.GetTempPath, 'puy-fifo-' + IntToStr(GetProcessId) + '-' +
      IntToStr(Random(1000000000)));
    Created := CreateDir(Temp);
    if Created then
      Break;
  end;
  Assert(Created);
  var Path := TPath.Combine(Temp, 'fifo');
  var Plain := TPath.Combine(Temp, 'plain');
  try
    TFifo.Create(Path);
    CheckFails('create',
      procedure
      begin
        TFifo.Create(Path);
      end);
    CheckFails('writer without a reader',
      procedure
      begin
        TFifo.OpenWriter(Path, 50);
      end);
    CheckFails('reader without a writer',
      procedure
      begin
        TFifo.OpenReader(Path, 50);
      end);

    // The reader starts first; the writer then waits for nothing.
    var Received := TTask.Future<string>(
      function: string
      begin
        Result := ReadRest(TFifo.OpenReader(Path, 10000));
      end);
    TTask.Yield;
    var Writer := TFifo.OpenWriter(Path, 10000);
    Writer.WriteText('first ');
    Sleep(20);
    Writer.WriteText('second');
    Writer.Close;
    WriteLn(Received.Value);

    // The writer starts first and retries until the reader opens.
    var Sent := TTask.Future(
      procedure
      begin
        var Late := TFifo.OpenWriter(Path, 10000);
        Late.WriteText('late writer');
      end);
    Sleep(50);
    WriteLn(ReadRest(TFifo.OpenReader(Path, 10000)));
    Sent.Wait;

    TFile.WriteAllText(Plain, 'plain');
    CheckFails('open a plain file',
      procedure
      begin
        TFifo.OpenReader(Plain, 1000);
      end);
    CheckFails('open a missing file',
      procedure
      begin
        TFifo.OpenWriter(TPath.Combine(Temp, 'missing'), 1000);
      end);
  finally
    DeleteFile(Path);
    DeleteFile(Plain);
    RemoveDir(Temp);
  end;
end.
