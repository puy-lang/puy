(*! puy
# `Acme.Text` comes in through `@acme/json`: the script does not depend on it directly
[dependencies]
"@acme/json" = "^1.0"
*)
uses Acme.Text;

WriteLn(Shout('hi'));
