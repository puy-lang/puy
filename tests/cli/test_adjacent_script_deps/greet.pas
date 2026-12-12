(*! puy
# `puy test greet_test.pas` follows the dependencies and `[runtime]` of this script
[dependencies]
"@acme/util" = { path = "util" }

[runtime]
log-level = "debug"
*)
uses Acme.Util;

function Doubled(N: Integer): Integer;
begin
  Result := Twice(N);
end;

WriteLn(Doubled(21));
