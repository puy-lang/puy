program StdinLines;

// The standard input is a pipe the page writes to while the program runs (docs/spec/web.md 4.2;
// the driver is the section stdin of web/run.mjs, whose lines start with "[js]"). The VM cuts
// the lines from the bytes, so pieces split in the middle of a line or of a character of UTF-8
// read the same; `Eof` waits until the next byte or the end comes.

begin
  WriteLn('ready');
  var S: string;
  while not Eof do
  begin
    ReadLn(S);
    WriteLn('line: ', S, ' (', Length(S), ' chars)');
  end;
  WriteLn('end of input');
end.
