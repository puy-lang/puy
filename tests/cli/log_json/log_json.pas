program LogJson;

// With `--format json` the runtime warnings are records of the log in JSON (`puy.log/1`;
// docs/spec/tasks.md 10).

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
