program LogLevelError;

// PUY_LOG_LEVEL=warn,puy.runtime=error leaves out the runtime warnings: the level for
// `puy.runtime` wins over the level for every logger.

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
