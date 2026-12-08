program LogLevelArgument;

// `--log-level` wins over PUY_LOG_LEVEL: the runtime warning is written although the variable
// leaves it out.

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
