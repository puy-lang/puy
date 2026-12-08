program LogOutputStdout;

// `--log-output stdout` writes the runtime warnings to standard output, after what the program
// wrote before them.

uses
  System.SysUtils, Puy.Tasks;

procedure Lose;
begin
  TTask.Future(procedure begin raise EInvalidOperation.Create('lost') end);
end;

begin
  WriteLn('before');
  Lose;
  TTask.Yield;
  WriteLn('after');
end.
