program IfLayout;
begin
  if A then B;
  if A then
    B;
  if A then
  begin
    B
  end;
  if A then
  begin
    B;
  end
  else
  begin
    C;
  end;
  if A then
    B
  else if C then
    D
  else E;
  if A then B else C;
  if A then else B;
  if A then;
end.
