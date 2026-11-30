// puy-test: clock=0
program IsolatesEnding;

// Once <main> has ended, the tasks left are canceled and run on (docs/spec/tasks.md 8.1); an
// isolate cannot be started from them (docs/spec/isolates.md 12.4).

uses
  System.SysUtils, Puy.Tasks, Puy.Isolates;

begin
  TTask.Future(
    procedure
    begin
      try
        Sleep(60000);
      except
        on ECanceledError do
        try
          TIsolate.Run(procedure begin end);
        except
          on E: Exception do
            WriteLn(E.ClassName, ': ', E.Message);
        end;
      end;
    end);
  TTask.Yield;
  WriteLn('main ends');
end.
