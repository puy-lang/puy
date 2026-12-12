(*! puy
# `puy lock hi.pas` writes the resolution to `hi.pas.lock` next to the script
[dependencies]
"@acme/util" = { path = "util" }
*)
uses Acme.Util;

WriteLn(Twice(4));
