program JsonDomMoveSubtree;

// Removing a pair and moving its subtree preserves the reference until the final owner releases it.
uses System.JSON;

type
  TTrackedArray = class(TJSONArray)
    destructor Destroy; override;
  end;

var
  Destroyed: Integer;

destructor TTrackedArray.Destroy;
begin
  Inc(Destroyed);
  inherited Destroy;
end;

procedure MoveSubtree;
begin
  var Source := TJSONObject.Create;
  var Dest := TJSONObject.Create;
  Source.AddPair('a', TTrackedArray.Create.Add(Int64(25)));
  var Detached := Source.RemovePair('a');
  Dest.AddPair('b', Detached.JsonValue);
  Detached := nil;
  Source := nil;
  WriteLn(Dest.ToJSON, ' destroyed: ', Destroyed);
  Dest := nil;
end;

begin
  MoveSubtree;
  WriteLn('destroyed: ', Destroyed);
end.
