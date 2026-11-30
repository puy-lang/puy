program SignalsDefaultShutdown;

// SIGINT nobody watches interrupts the program (docs/design/process.md 7.1): the waits of the
// program task, of the other tasks and of the isolates raise EInterrupted, which `except`
// catches; a wait after that raises it again (the program keeps ending), a wait in the handler
// does not; the program then ends by the signal (exit status 130) with no warning of the
// isolate it stopped.
uses
  System.SysUtils, Puy.Process, Puy.Tasks, Puy.Isolates;

function Caught: string;
begin
  try
    Sleep(60000);
    Result := 'not interrupted';
  except
    on E: Exception do
      Result := E.ClassName + ': ' + E.Message;
  end;
end;

begin
  var T := TTask.Future<string>(function: string begin Result := Caught end);
  var I := TIsolate.Run<string>(function: string begin Result := Caught end);
  try
    // The shell's parent is this process
    TCommand.Create('/bin/sh').Args(['-c', 'kill -INT $PPID']).Status;
    Sleep(60000);
  except
    on E: EInterrupted do
    begin
      WriteLn('main: ', E.Message);
      WriteLn('task: ', T.Value);
      WriteLn('isolate: ', I.Value);
    end;
  end;
  try
    Sleep(10);
  except
    on E: EInterrupted do
      WriteLn('again: ', E.Message);
  end;
  WriteLn('main ends');
end.
