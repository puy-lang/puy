// puy-test: test-ext
// Only enabled declarations reach the compiler and the native call table.
program ExtCfg;
uses TestExt.Cfg;
var
  P: TProbe;
begin
  P := TProbe.Create;
  WriteLn(Answer);
  WriteLn(P.ReadNumber);
end.
