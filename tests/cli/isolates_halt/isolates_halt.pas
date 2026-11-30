program IsolatesHalt;

// Halt in any isolate ends the whole program with its exit code (docs/spec/isolates.md 13.3):
// the isolate runs its finally blocks, and the main isolate gets Halt at its next wait, which
// an except block does not catch, then runs its finally blocks. ExitCode set in an isolate
// without Halt does not change the exit code; ExitCode set before a Halt without an argument
// does. Only the first Halt counts: another isolate that runs Halt(6) in a finally block while
// it is canceled does not change the exit code.

uses
  System.SysUtils, Puy.Tasks, Puy.Isolates;

var
  F, Later: ITask;
begin
  Later := TIsolate.Run(
    procedure
    begin
      try
        Sleep(60000);
      finally
        Halt(6);
      end;
    end);
  TIsolate.Run(procedure begin ExitCode := 9 end).Wait;
  WriteLn('ExitCode of the main isolate: ', ExitCode);
  F := TIsolate.Run(
    procedure
    begin
      try
        Sleep(10);
        ExitCode := 3;
        Halt;
      finally
        WriteLn('isolate: finally');
      end;
    end);
  try
    try
      Sleep(60000);
      WriteLn('not reached');
    except
      on E: Exception do
        WriteLn('caught ', E.ClassName);
    end;
  finally
    WriteLn('main: finally, ExitCode ', ExitCode);
  end;
  WriteLn('not reached either');
end.
