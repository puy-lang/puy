program StdinFixedText;

// The input fixed at the start (a string or bytes) reads as before (docs/spec/web.md 4.2): all
// of it, then the end. `run.stdin` is there all the same, but it is not a pipe: `write` and
// the stream `writable` are refused, `close` does nothing.

begin
  var S: string;
  while not Eof do
  begin
    ReadLn(S);
    WriteLn('line: ', S);
  end;
  WriteLn('end of input');
end.
