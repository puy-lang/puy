// puy-test: native-only, test-child
program ProcessTimeoutKills;

// Output and Status kill the child when a timeout ends them: a child that would write to a pipe
// after the timeout never does. The pipe is a FIFO on Unix and a named pipe on Windows. The
// child sleeps longer than the runner keeps the stopped clock still for a wait on it (one second
// of real time), so that the timeout ends it first.
uses
  System.SysUtils, Puy.IO, Puy.IO.Pipes, Puy.Process, Puy.Tasks;

type
  // The read end the parent waits on, and the path the child opens to write.
  TLatePipe = record
    Path: string;
    Fifo: Boolean;
    Listener: TNamedPipeListener;
  end;

function OpenLatePipe(const Name: string): TLatePipe;
begin
  Result := Default(TLatePipe);
  Result.Path := GetEnvironmentVariable('PUY_TEST_TMP') + PathDelim + Name;
  Result.Fifo := True;
  try
    TFifo.Create(Result.Path);
  except
    // A FIFO left by an earlier run serves as well.
    on E: EInOutError do
      if E.ErrorKind <> TIOErrorKind.ekAlreadyExists then
        raise;
    // Windows has no FIFOs: the child connects to a named pipe instead.
    on E: ENotSupportedException do
    begin
      Result.Fifo := False;
      Result.Listener := TNamedPipeListener.Listen(Name);
      Result.Path := Result.Listener.Path;
    end;
  end;
end;

// Waits for the child's write for longer than the child would have slept.
procedure ExpectNothing(const Pipe: TLatePipe);
begin
  try
    var Stream: TIOStream;
    if Pipe.Fifo then
      Stream := TFifo.OpenReader(Pipe.Path, 1500)
    else
      Stream := Pipe.Listener.Accept(1500);
    var Buffer: TBytes;
    SetLength(Buffer, 16);
    var Count := Stream.Read(Buffer, Length(Buffer));
    WriteLn('received [', TEncoding.UTF8.GetString(Buffer, 0, Count).Trim, ']');
  except
    on E: ETimeoutError do WriteLn('nothing received');
  end;
  if Pipe.Listener <> nil then
    Pipe.Listener.Close;
end;

begin
  var ProgramName := GetEnvironmentVariable('PUY_TEST_CHILD');

  var Pipe := OpenLatePipe('process_timeout_kills_output');
  try
    TTask.WithTimeout(100,
      procedure
      begin
        TCommand.Create(ProgramName).Args(['late-write', '1500', Pipe.Path]).Output;
      end);
  except
    on E: ETimeoutError do WriteLn('Output: ', E.ClassName);
  end;
  ExpectNothing(Pipe);

  Pipe := OpenLatePipe('process_timeout_kills_status');
  try
    TTask.WithTimeout(100,
      procedure
      begin
        TCommand.Create(ProgramName).Args(['late-write', '1500', Pipe.Path]).Status;
      end);
  except
    on E: ETimeoutError do WriteLn('Status: ', E.ClassName);
  end;
  ExpectNothing(Pipe);
end.
