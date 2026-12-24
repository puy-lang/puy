program ProcessFullOutput;

// The standard output is a stream nobody reads for a while (the option `stdout`;
// docs/spec/web.md 4.1): the writes wait for room, also in the finalization, and what is left in
// the buffer at the end is written without the program hanging.

uses System.SysUtils;

begin
  for var I := 1 to 5000 do
    WriteLn(I, ' ', StringOfChar('x', 60));
  WriteLn('the end');
end.
