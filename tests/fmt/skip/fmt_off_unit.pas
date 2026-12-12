unit FmtOffUnit;
// `off` without `on` keeps the rest of its list: in the interface, its declarations after it; at
// the top level, the sections after it to the `end` of the unit
interface
procedure Run  ;
// puy-fmt: off
procedure   Kept  ;
function    AlsoKept  :  Integer;
// puy-fmt: off
implementation
procedure Run  ;
begin
end;
initialization
  Run  ;
end.
