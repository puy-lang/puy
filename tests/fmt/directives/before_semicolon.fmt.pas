program BeforeSemicolon;
var
  X: Integer;
begin
  X := 1   {$IFDEF FOO} + 2 {$ENDIF};
  WriteLn(X);
end.
