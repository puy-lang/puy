program JsonDomApi;

// Exercise the shared JSON DOM calls, with the unit name used by the XE4 runner.
uses
  {$IFDEF PUY}
  System.JSON;
  {$ELSE}
    {$IFDEF VER250}
  Data.DBXJSON;
    {$ELSE}
  System.JSON;
    {$ENDIF}
  {$ENDIF}

var
  Parsed: TJSONValue;
  Obj: TJSONObject;
  Arr: TJSONArray;
  Pair: TJSONPair;
begin
  Parsed := TJSONObject.ParseJSONValue('{"name":"Puy"}');
  Obj := TJSONObject(Parsed);
  WriteLn(Obj.Get('name').JsonValue.Value);
  Arr := TJSONArray.Create;
  Arr.AddElement(TJSONString.Create('a'));
  Arr.AddElement(TJSONNumber.Create(42));
  Obj.AddPair('items', Arr);
  WriteLn(Obj.ToString);
  Pair := Obj.RemovePair('name');
  WriteLn(Pair.JsonString.Value, '=', Pair.JsonValue.Value);
  WriteLn(Obj.ToString);
  {$IFNDEF PUY}
  Pair.Free;
  Parsed.Free;
  {$ENDIF}
end.
