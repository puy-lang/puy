program HelperRecordFieldMissing;

// E0700 (objects.md 10.4): a member that neither a record field's type nor its helpers have,
// called with arguments through a chain of record fields, is reported on that member with the
// field's type, not on the field.

type
  TPoint = record
    X: Integer;
  end;

  TPointHelper = record helper for TPoint
    function Times(K: Integer): Integer;
  end;

  THolder = record
    P: TPoint;
  end;

function TPointHelper.Times(K: Integer): Integer;
begin
  Result := Self.X * K;
end;

var
  H: THolder;
begin
  H.P.X := 2;
  WriteLn(H.P.Nope(3));
end.
