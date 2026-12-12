(*! puy
[dependencies]
"@acme/util" = { path = "../lib" } # keep this comment
*)
program Hi;

uses Acme.Util;

begin
  WriteLn(Twice(21));
end.
