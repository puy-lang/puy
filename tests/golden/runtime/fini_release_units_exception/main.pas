// A failing global destructor must not prevent the last unit from releasing its globals.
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
