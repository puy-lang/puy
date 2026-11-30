program IsolatesHaltCode;

// Halt(N) in an isolate ends the program with the exit code N, whatever ExitCode of the isolate
// or of the main isolate is (docs/spec/isolates.md 13.3 step 2).

uses
  System.SysUtils, Puy.Tasks, Puy.Isolates;

begin
  ExitCode := 2;
  TIsolate.Run(
    procedure
    begin
      ExitCode := 3;
      Halt(4);
    end).Wait;
  WriteLn('not reached');
end.
