// puy-test: variable-dump, skip-web
// The variables of a script's `var` blocks are inline variables where they are written: one
// declared after the statement that stopped is not shown.

uses
  System.SysUtils;

procedure Fail;
begin
  raise EInvalidOperation.Create('stop');
end;

var
  First: Integer = 1;
  Second: string;

WriteLn(First);
for var I := 1 to 2 do
  WriteLn(I);
Fail;

var
  Third: Integer;
  Fourth: Integer = 4;

Third := 3;
WriteLn(Third + Fourth);
Second := 'x';
WriteLn(Second);
