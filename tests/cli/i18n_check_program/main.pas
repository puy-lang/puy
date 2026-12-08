// `puy i18n check` with a program compares the translations with the texts extracted from it,
// not with the template in the directory (which is out of date here).
program Hi;

resourcestring
  SHi = 'Hi';

begin
  WriteLn(SHi);
end.
