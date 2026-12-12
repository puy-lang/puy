program UnreadableAfterItem;
// An inactive branch that does not parse when active starts on the line of the item before it:
// the item is kept with it, up to the directive closing the branch, and the rest is formatted
const
    A = 1; {$IFDEF NEVER} B = ; {$ENDIF}
    C = 2;

procedure P; forward; {$IFDEF NEVER} junk junk; {$ENDIF}

    procedure Q; forward; { note } {$IFDEF NEVER} junk; {$ENDIF}

procedure Q;
begin
end;

procedure P;
begin
    WriteLn(A);   {$IFDEF NEVER} X := ; {$ENDIF}
      WriteLn(C);
    WriteLn(C)  {$IFDEF NEVER} ; ; := {$ENDIF}
end;

var X: Integer;
begin
  X:=1; {$IFDEF NEVER} X := ;
  Y := ; {$ENDIF}
     P;
end.
