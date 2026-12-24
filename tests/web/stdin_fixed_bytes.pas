program StdinFixedBytes;

// The input fixed at the start as bytes (the case's .in, which the runner reads into a
// Uint8Array) reads as before (docs/spec/web.md 4.2): all of it, then the end.

begin
  var S: string;
  while not Eof do
  begin
    ReadLn(S);
    WriteLn('line: ', S);
  end;
  WriteLn('end of input');
end.
