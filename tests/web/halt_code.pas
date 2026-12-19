program HaltCode;

// `Halt` ends the program with its exit code, which the glue's `start` resolves with; the
// output written before is all there.

begin
  WriteLn('before');
  if ParamCount = 0 then
    Halt(3);
  WriteLn('not reached');
end.
