// `update --format json` counts the messages without the header, also for a translation that had
// no header (an empty file) and a program with no texts to translate.
program Quiet;

begin
  WriteLn('nothing to translate');
end.
