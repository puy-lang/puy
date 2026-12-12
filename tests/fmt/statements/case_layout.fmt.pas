program CaseLayout;
begin
  case Kind of
    TKind.A: WriteLn('a');
    TKind.B, TKind.C:
      WriteLn('b or c');
    TKind.D..TKind.F:
    begin
      WriteLn('d to f');
    end;
  else
    WriteLn('other');
    Inc(Others);
  end;
  case Code of
    1: ;
  end;
end.
