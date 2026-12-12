program Loops;
begin
  while I < 10 do Inc(I);
  while I < 10 do
    Inc(I);
  while I < 10 do
  begin
    Inc(I)
  end;
  for I := 1 to 10 do WriteLn(I);
  for var J := 10 downto 1 do
  begin
    WriteLn(J);
  end;
  for var S in Items do WriteLn(S);
  while Busy do;
  repeat
    Dec(I)
  until I = 0;
  repeat
    A;
    B;
  until Done;
  repeat
  until True;
end.
