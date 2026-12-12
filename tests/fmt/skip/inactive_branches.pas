program InactiveBranches;
// Every branch is formatted, each in a reading of its own: DEBUG is defined in the first one
begin
{$IFDEF DEBUG}
    WriteLn(  'debug');
{$ELSE}
      WriteLn('release'  );   Halt  ;
{$ENDIF}
  {$IF Defined(LINUX)}
  A:=1;
  {$ELSEIF Defined(WINDOWS)}
     B:=2; // windows
  {$ELSE}
        C:=3;
  {$ENDIF}
{$IFDEF OUTER}
   X  :=  1;
  {$IFDEF INNER}
         Y  :=  2;
  {$ELSE}
         Z  :=  3;
  {$ENDIF}
{$ENDIF}
  {$IFDEF EMPTY}
  {$ENDIF}
end.
