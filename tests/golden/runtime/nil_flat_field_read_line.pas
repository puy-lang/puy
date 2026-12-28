program NilFlatFieldReadLine;

// Passing a record field of `nil` whole raises on the line that reads it (objects.md 14.4), not
// in the routine called.

type
  TPoint = record
    X, Y: Integer;
  end;

  TNode = class
    P: TPoint;
  end;

procedure Show(const P: TPoint);
begin
  WriteLn('called ', P.X);
end;

var
  Node: TNode;
begin
  Node := nil;
  Show(
    Node.P
  );
end.
