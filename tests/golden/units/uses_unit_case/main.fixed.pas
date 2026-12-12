// An item of `uses` must be spelled as the unit's file is named, and a unit of the standard
// library as it is declared (E2511, docs/spec/units.md 2.2); `puy fix` rewrites the spelling,
// in the units too. Qualified references and aliases may be spelled in any case.
program Main;

uses Models.User, System.SysUtils, Greeting as G;

begin
  WriteLn(Models.User.UserName);
  WriteLn(g.Hello);
  WriteLn(SYSTEM.SYSUTILS.IntToStr(1))
end.
