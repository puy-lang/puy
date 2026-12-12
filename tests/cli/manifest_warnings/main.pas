program Main;

uses
  Helper;

procedure P(A: Integer);
var
  X: Integer;
begin
end;

{$WARN unused-variable ON}
procedure Q;
var
  Y: Integer;
begin
end;

{$WARN unused-variable DEFAULT}
procedure R;
var
  Z: Integer;
begin
  Exit;
  WriteLn(1);
end;

begin
  P(1);
  Q;
  R;
  Help(2);
end.
