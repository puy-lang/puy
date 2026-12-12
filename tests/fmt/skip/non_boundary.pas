program NonBoundary;
// A directive outside a boundary keeps the smallest statement holding it, and only that
begin
  Before  ;
  if {$IFDEF X} A {$ELSE} B {$ENDIF} then
      C;
  Call(1,   {$IFDEF X} 2 {$ELSE} 3 {$ENDIF});
  if A then
  begin
    Inner  ;
    Call(  {$IFDEF X} 2 {$ENDIF});
  end;
  After  ;
end.
