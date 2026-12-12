program ReadEofEmptyLineStart;

// Looking ahead does not consume the final empty line, but reading its text starts the line.

var
  S: string;
begin
  ReadLn(S);
  WriteLn(Eoln, ' ', Eof, ' ', Eof);
  Read(S);
  WriteLn('[', S, '] ', Eof, ' ', Eoln);
end.
