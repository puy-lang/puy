// Initialization chooses the first ready unit by name after both sets of dependencies.
// Each unit is initialized once and finalized in reverse order
// (docs/spec/units.md 5.2, 5.4).
program Main;

uses Alpha, Beta;

begin
  WriteLn('main');
end.
