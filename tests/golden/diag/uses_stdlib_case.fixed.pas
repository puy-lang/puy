// A unit of the standard library is found ignoring case, but `uses` must spell it as declared
// (E2511, docs/spec/units.md 2.2): a safe fix rewrites it.
uses System.Generics.Collections, System.SysUtils;
var L := TList<Integer>.Create;
L.Free;
WriteLn(IntToStr(1));
