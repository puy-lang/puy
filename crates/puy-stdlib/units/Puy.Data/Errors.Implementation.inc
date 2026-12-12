// The text of a value in a message: cut after 100 code points, as the conversions do.
function DbShownText(const S: string): string;
begin
  var Points := 0;
  var I := 1;
  while I <= Length(S) do
  begin
    if Points = 100 then
      Exit('''' + Copy(S, 1, I - 1) + #$2026 + '''');
    if (Ord(S[I]) >= $D800) and (Ord(S[I]) <= $DBFF) and (I < Length(S)) and
        (Ord(S[I + 1]) >= $DC00) and (Ord(S[I + 1]) <= $DFFF) then
      Inc(I);
    Inc(I);
    Inc(Points);
  end;
  Result := '''' + S + '''';
end;
