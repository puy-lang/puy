(*! puy
# The dependencies of a script: from the default source of `config.toml`, and by a path from
# the directory of the script
[dependencies]
"@acme/json" = "^1.0"
"@acme/util" = { path = "../util" }
*)
uses Acme.Json, Acme.Util;

WriteLn(Quote('hi'), ' ', Twice(21));
