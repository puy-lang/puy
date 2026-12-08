program LogFormatEnv;

// PUY_LOG_FORMAT=json writes the runtime warnings as JSON lines without `--format json`
// (docs/spec/tasks.md 10).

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
