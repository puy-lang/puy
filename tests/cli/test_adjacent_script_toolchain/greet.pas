(*! puy
# The test follows the toolchain of the script next to it
toolchain = "99.0.0"
*)
function Greet: string;
begin
  Result := 'hi';
end;

WriteLn(Greet);
