(*! puy
# The resolution goes to `cache/scripts/` of the home of puy, named by the hash of the metadata
[dependencies]
"@acme/util" = { path = "util" }
*)
uses Acme.Util;

WriteLn(Twice(4));
