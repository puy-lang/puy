program HelperRecordField;

// A record helper's method called on a record field reached through a chain of record fields
// (objects.md 10.4), with and without arguments, on an array element's field, a class field and
// a `const` parameter's field; a method that writes `Self` changes the field in place.

type
  TPoint = record
    X: Integer;
  end;

  TPointHelper = record helper for TPoint
    function Times(K: Integer): Integer;
    function Twice: Integer;
    procedure Scale(K: Integer);
    procedure MoveBy(DX, DY: Integer);
  end;

  THolder = record
    P: TPoint;
  end;

  TOuter = record
    H: THolder;
  end;

  TBox = class
  public
    P: TPoint;
  end;

function TPointHelper.Times(K: Integer): Integer;
begin
  Result := Self.X * K;
end;

function TPointHelper.Twice: Integer;
begin
  Result := Self.X * 2;
end;

procedure TPointHelper.Scale(K: Integer);
begin
  Self.X := Self.X * K;
end;

procedure TPointHelper.MoveBy(DX, DY: Integer);
begin
  X := X + DX + DY;
end;

procedure ShowConst(const H: THolder);
begin
  WriteLn(H.P.Times(4));
end;

var
  H: THolder;
  O: TOuter;
  B: TBox;
  L: TPoint;
  A: array[0..1] of THolder;
begin
  H.P.X := 2;
  WriteLn(H.P.Times(3));
  WriteLn(H.P.Twice);
  H.P.Scale(5);
  WriteLn(H.P.X);
  H.P.MoveBy(1, 2);
  WriteLn(H.P.X);
  ShowConst(H);
  O.H.P.X := 7;
  WriteLn(O.H.P.Times(2));
  O.H.P.Scale(3);
  WriteLn(O.H.P.X);
  A[1].P.X := 4;
  WriteLn(A[1].P.Times(5));
  A[1].P.Scale(2);
  WriteLn(A[1].P.X);
  B := TBox.Create;
  try
    B.P.X := 3;
    WriteLn(B.P.Times(3));
    B.P.Scale(4);
    WriteLn(B.P.X);
  finally
    B.Free;
  end;
  L := H.P;
  WriteLn(L.Times(2));
end.
