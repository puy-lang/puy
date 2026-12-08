program JsonDomUnavailable;

// Manual ownership and legacy DOM members report the replacement API.
uses System.JSON;
begin
  var Obj := TJSONObject.Create;
  var Arr := TJSONArray.Create;
  WriteLn(Obj.Owned, Obj.Size, Arr.Size);
  Arr.Get(0);
  Obj.Free;
end.
