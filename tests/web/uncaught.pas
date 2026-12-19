program Uncaught;

// An uncaught exception is reported on standard error, and the report comes back with the
// result of `start` (docs/design/wasm.md 4.4); the exit code is 1.

uses System.SysUtils;

procedure Fail;
begin
  raise EInvalidOperation.Create('something went wrong');
end;

begin
  WriteLn('start');
  Fail;
end.
