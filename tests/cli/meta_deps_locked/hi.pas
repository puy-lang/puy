(*! puy
# `--locked` needs `hi.pas.lock` next to the script: the resolution in the cache does not count
[dependencies]
"@acme/util" = { path = "util" }
*)
uses Acme.Util;

WriteLn(Twice(4));
