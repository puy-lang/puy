program ScanLengths;
{ Pos and Copy look at many characters at a time: strings of every length up to two blocks of 64
  and some more, with what is searched for (or the one character that is not ASCII) at every
  position, must give the same as looking at each character. }

const
  Longest = 140;

var
  Checks, Wrong: Integer;

procedure Check(Got, Want: Integer);
begin
  Checks := Checks + 1;
  if Got <> Want then
    begin
      Wrong := Wrong + 1;
      if Wrong <= 5 then
        WriteLn('check ', Checks, ': ', Got, ' for ', Want);
    end;
end;

function Filled(C: Char; Len: Integer): string;
var
  I: Integer;
begin
  Result := '';
  for I := 1 to Len do
    Result := Result + C;
end;

{ In text of the character C, which is ASCII or not }
procedure Search(C: Char);
var
  Len, At: Integer;
  S, T: string;
begin
  for Len := 0 to Longest do
    begin
      S := Filled(C, Len);
      Check(Pos('=', S), 0);
      Check(Pos(C + '=', S), 0);
      for At := 1 to Len do
        begin
          T := S;
          T[At] := '=';
          Check(Pos('=', T), At);
          if At > 1 then
            { The first character is at every position before it }
            Check(Pos(C + '=', T), At - 1);
          if At < Len then
            begin
              Check(Pos('=' + C, T), At);
              { Of two, the first }
              T[Len] := '=';
              Check(Pos('=', T), At);
            end;
        end;
    end;
end;

procedure Cut;
var
  Len, At: Integer;
  S, T: string;
begin
  for Len := 0 to Longest do
    begin
      { All ASCII, cut from a string that is not }
      S := 'é' + Filled('x', Len);
      T := Copy(S, 2, Len);
      Check(Length(T), Len);
      Check(Ord(T = Filled('x', Len)), 1);
      for At := 1 to Len do
        begin
          S := 'é' + Filled('x', Len);
          S[At + 1] := 'é';
          T := Copy(S, 2, Len);
          Check(Pos('é', T), At);
          Check(Length(T), Len);
        end;
    end;
end;

begin
  Checks := 0;
  Wrong := 0;
  Search('x');
  Search('é');
  Cut;
  WriteLn(Checks, ' checks, ', Wrong, ' wrong');
end.
