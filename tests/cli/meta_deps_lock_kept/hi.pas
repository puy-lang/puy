(*! puy
# `hi.pas.lock` keeps `@acme/json` 1.2.0 though the repository has 1.3.0
[dependencies]
"@acme/json" = "^1.0"
*)
uses Acme.Json;

WriteLn(Quote('hi'));
