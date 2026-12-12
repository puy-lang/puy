(*! puy
# The tests of scripts with different inline metadata are run apart
[runtime]
log-level = "debug"
*)
function Name: string;
begin
  Result := 'one';
end;

WriteLn(Name);
