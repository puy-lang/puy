program HelperRecordFieldConst;

// A record helper's method that writes `Self`, called on a field of a `const` parameter
// (objects.md chapter 6, 10.4): the field is not writable, so the method writes a temporary copy
// and the parameter keeps its value. FPC passes the field itself, so this is not a `diff/` case.

type
  TPoint = record
    X: Integer;
  end;

  TPointHelper = record helper for TPoint
    procedure Scale(K: Integer);
  end;

  THolder = record
    P: TPoint;
  end;

procedure TPointHelper.Scale(K: Integer);
begin
  Self.X := Self.X * K;
end;

procedure ScaleConst(const H: THolder);
begin
  H.P.Scale(3);
  WriteLn(H.P.X);
end;

var
  H: THolder;
begin
  H.P.X := 2;
  ScaleConst(H);
  WriteLn(H.P.X);
end.
