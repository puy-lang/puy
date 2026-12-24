// Without finalization blocks, global destructors still run in reverse initialization order.
program Main;

uses FirstUnit, SecondUnit;

var
  Mine: TKept;

begin
  First := TKept.Create;
  First.Name := 'first';
  Second := TKept.Create;
  Second.Name := 'second';
  Mine := TKept.Create;
  Mine.Name := 'program';
end.
