// A translation that cannot be read stops `puy i18n update` before anything is written.
program Broken;

resourcestring
  SHello = 'Hello';

begin
  WriteLn(SHello);
end.
