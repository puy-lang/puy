// `--format json` reports the file written and the warnings in one line on stdout, and `-o`
// chooses the template's path.
program Count;

uses System.SysUtils, Puy.Translations;

begin
  WriteLn(TrN('%d cat', '%d cats', 2));
  WriteLn(TrN('%d cat', '%d kittens', 2));
end.
