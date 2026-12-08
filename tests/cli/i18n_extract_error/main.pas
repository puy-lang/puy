// A program that does not compile is reported as by `puy check`, and nothing is written.
program Bad;

uses Puy.Translations;

var
  S: string;

begin
  S := 'x';
  WriteLn(TrN(S, 'many', 2));
end.
