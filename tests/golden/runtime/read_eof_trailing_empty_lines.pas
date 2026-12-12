program ReadEofTrailingEmptyLines;

// `Eof` leaves each trailing empty line available to `ReadLn` (semantics.md 6.2).

var
  S: string;
  N: Integer;
begin
  N := 0;
  while not Eof do
  begin
    ReadLn(S);
    Inc(N);
    WriteLn(N, ': [', S, ']');
  end;
  WriteLn(Eof, ' ', Eoln);
end.
