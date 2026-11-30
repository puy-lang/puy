program DumpStdio;

// The hir and bytecode dumps of standard I/O (semantics.md 9, bytecode.md 2.17):
// `Read` and `ReadLn` use their own begin/end instructions, `Write(ErrOutput, …)` uses
// `Console.WriteError`, and `Flush`, `Eof` and `Eoln` use their corresponding intrinsics.

var
  I: Integer;
  C: Char;
  S: string;
  D: Double;
  M: Currency;
begin
  ReadLn(I, C, S);
  Read(Input, D, I, M);
  ReadLn;
  WriteLn(ErrOutput, 'e', sLineBreak, I);
  Write(Output, C, D, M);
  Flush(Output);
  Flush(ErrOutput);
  if Eof or Eoln(Input) then
    WriteLn(S);
end.
