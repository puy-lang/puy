uses
  System.SysUtils;
var Total := 0;
procedure Add(X: Integer);
begin
  Total := Total + X
end;
Add(1);
Add(2);
WriteLn(Total);
