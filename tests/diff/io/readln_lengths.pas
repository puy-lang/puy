program ReadlnLengths;
{ The line break is searched for many bytes at a time: lines of every length from 0 to 140 (two
  blocks of 64 and some more), one after the other, are each read whole. The line of length N is N
  times a letter that changes from line to line; the last line has no line break. }
var
  S: string;
  N, I, Wrong: Integer;
  C: Char;
begin
  Wrong := 0;
  for N := 0 to 140 do
    begin
      ReadLn(S);
      if Length(S) <> N then
        begin
          Wrong := Wrong + 1;
          WriteLn('line ', N, ': length ', Length(S));
        end;
      C := Chr(Ord('a') + N mod 26);
      for I := 1 to Length(S) do
        if S[I] <> C then
          Wrong := Wrong + 1;
    end;
  WriteLn(Wrong, ' wrong');
  WriteLn(Eof);
end.
