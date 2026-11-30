// puy-test: test-pipes, clock=0
program FifoBasic;

// A writer opens once a reader has the FIFO open, and the reader's open completes with the
// first bytes. The reader sees the end once the writer closes; a writer without a reader fails.
uses
  System.SysUtils, System.Classes, Puy.IO, Puy.IO.Pipes, Puy.Tasks;

procedure Show(E: Exception);
begin
  if E is EInOutError then
    WriteLn(E.ClassName, ' ', EInOutError(E).ErrorKind, ': ', E.Message)
  else
    WriteLn(E.ClassName, ': ', E.Message);
end;

function ReadRest(Stream: TIOStream): string;
begin
  Result := '';
  var Buffer: TBytes;
  SetLength(Buffer, 4);
  var Count := Stream.Read(Buffer, Length(Buffer));
  while Count > 0 do
  begin
    Result := Result + TEncoding.UTF8.GetString(Buffer, 0, Count);
    Count := Stream.Read(Buffer, Length(Buffer));
  end;
end;

procedure WriteText(Stream: TIOStream; const Text: string);
begin
  var Bytes := TEncoding.UTF8.GetBytes(Text);
  Stream.WriteBuffer(Bytes, Length(Bytes));
end;

begin
  try
    TFifo.Create('');
  except
    on E: Exception do Show(E);
  end;
  try
    TFifo.OpenReader('a' + #0, 0);
  except
    on E: Exception do Show(E);
  end;
  try
    TFifo.OpenWriter('', -2);
  except
    on E: Exception do Show(E);
  end;
  try
    TFifo.OpenReader('/tmp/missing', 0);
  except
    on E: Exception do Show(E);
  end;

  TFifo.Create('/tmp/fifo');
  try
    TFifo.Create('/tmp/fifo');
  except
    on E: Exception do Show(E);
  end;
  try
    TFifo.OpenWriter('/tmp/fifo', 20);
  except
    on E: Exception do Show(E);
  end;
  try
    TFifo.OpenReader('/tmp/fifo', 20);
  except
    on E: Exception do Show(E);
  end;

  var Received := TTask.Future<string>(
    function: string
    begin
      var Reader := TFifo.OpenReader('/tmp/fifo');
      WriteLn(Reader.CanSeek, ' ', Reader.ReadTimeout);
      Result := ReadRest(Reader);
    end);
  var Writer := TFifo.OpenWriter('/tmp/fifo', 1000);
  WriteText(Writer, 'first ');
  WriteText(Writer, 'second');
  Writer.Close;
  WriteLn(Received.Value);

  var Reader: TPipeReader := nil;
  var Opened := TTask.Future(
    procedure
    begin
      Reader := TFifo.OpenReader('/tmp/fifo');
    end);
  Writer := TFifo.OpenWriter('/tmp/fifo');
  WriteText(Writer, 'x');
  Opened.Wait;
  Reader.Close;
  try
    WriteText(Writer, 'y');
  except
    on E: Exception do Show(E);
  end;
end.
