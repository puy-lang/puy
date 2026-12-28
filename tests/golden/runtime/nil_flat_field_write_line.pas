program NilFlatFieldWriteLine;

// Writing a record field of `nil` whole raises on the line of the assignment (objects.md 14.4).

type
  TPoint = record
    X, Y: Integer;
  end;

  TNode = class
    P: TPoint;
  end;

var
  Node: TNode;
begin
  Node := nil;
  Node.P := Default(TPoint);
end.
