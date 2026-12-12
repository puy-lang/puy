(*! puy
# The tests of scripts with different inline metadata are run apart
[runtime]
log-level = "info"
*)
function Name: string;
begin
  Result := 'two';
end;

WriteLn(Name);
