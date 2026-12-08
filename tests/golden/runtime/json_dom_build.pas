program JsonDomBuild;

// Build and mutate a JSON tree through the public DOM API, including the indexed lookup boundary.
uses System.JSON, System.JSON.Writers, System.SysUtils;

procedure ShowIndexes(const Obj: TJSONObject; const First, Last: string);
begin
  WriteLn(Obj.Count, ': ', Obj.Get(First).JsonValue.Value, ' ', Obj.GetValue(Last).Value,
    ' ', Obj.Get(1).JsonString.Value, ' ', Obj.Pairs[1].JsonValue is TJSONArray);
end;

begin
  var Pair := TJSONPair.Create('first', TJSONString.Create('雪'));
  var Obj := TJSONObject.Create(Pair);
  WriteLn('inserted pair: ', Obj.Get('first') = Pair);
  var Arr := TJSONArray.Create(TJSONNumber.Create(0), TJSONNull.Create);
  var NoValue: TJSONValue := nil;
  Arr.Add('a').Add(7).Add(Double(2.5)).Add(True).Add(NoValue);
  Obj.AddPair(TJSONString.Create('array'), Arr).AddPair('ref', Arr);
  Obj.AddPair('first', 'replaced').AddPair('int', -2).AddPair('double', 1.25);
  Obj.AddPair('bool', False).AddPair('nil', NoValue);
  Obj.AddPair(TJSONPair.Create('eighth', TJSONNumber.Create(8)));
  ShowIndexes(Obj, 'first', 'eighth');
  Obj.AddPair('ninth', Int64(9));
  Obj.AddPair('first', Pair.JsonValue);
  ShowIndexes(Obj, 'first', 'ninth');
  WriteLn('kept pair: ', Pair.JsonValue.Value, ' ', Obj.Get('first') = Pair);
  WriteLn('key case: ', Obj.Get('First') = nil, ' ', Obj.GetValue('missing') = nil);
  WriteLn('removed: ', Obj.RemovePair('array').JsonValue = Arr, ' ',
    Obj.RemovePair('unknown') = nil, ' ', Obj.GetValue('ninth').Value);
  Obj.AddPair('array', Arr);

  WriteLn('removed item: ', Arr.Remove(1).Null, ' ', Arr.Count);
  Arr.AddElement(TJSONNumber.Create(10));
  WriteLn('shared: ', Obj.GetValue('ref') = Obj.GetValue('array'));
  for var Entry in Obj do
    Write(Entry.JsonString.Value, '|');
  WriteLn;
  for var Item in Arr do
    Write(Item.Value, '|');
  WriteLn;

  WriteLn(Obj.ToJSON);
  WriteLn('ToString: ', Obj.ToString = Obj.ToJSON, ' empty container value: [', Obj.Value, ']');
  var Copy := TJSONObject(Obj.Clone);
  WriteLn('clone: ', Copy.ToJSON = Obj.ToJSON, ' ',
    Copy.GetValue('ref') <> Copy.GetValue('array'), ' ', Copy.GetValue('ref') <> Arr);
  WriteLn('cloned scalars: ', Copy.GetValue('first') <> Obj.GetValue('first'), ' ',
    Copy.Get('first').JsonString <> Obj.Get('first').JsonString);
  TJSONArray(Copy.GetValue('array')).Add('new');
  WriteLn('original unaffected: ', Arr.Count, ' ', TJSONArray(Copy.GetValue('ref')).Count);

  var Small := TJSONObject.Create(TJSONPair.Create('', TJSONArray.Create(TJSONString.Create('雪'))));
  WriteLn(Small.Format(0));
  WriteLn(Small.Format(2));
  WriteLn(Small.Format);
  var Writer := TJsonTextWriter.Create;
  Writer.EscapeNonAscii := True;
  Writer.WriteStartArray;
  Small.WriteTo(Writer);
  Writer.WriteEndArray;
  WriteLn(Writer.ToString);

  try
    Obj.Get(-1);
  except
    on E: ERangeError do WriteLn(E.Message);
  end;
  try
    Arr.Remove(99);
  except
    on E: ERangeError do WriteLn(E.Message);
  end;
  try
    WriteLn(TJSONArray.Create[0].Value);
  except
    on E: ERangeError do WriteLn(E.Message);
  end;
  try
    var NoPair: TJSONPair := nil;
    Obj.AddPair(NoPair);
  except
    on EArgumentException do WriteLn('nil pair rejected');
  end;
  try
    var NoKey: TJSONString := nil;
    TJSONPair.Create(NoKey, nil);
  except
    on EArgumentException do WriteLn('nil key rejected');
  end;
  try
    Obj.WriteTo(nil);
  except
    on EArgumentException do WriteLn('nil writer rejected');
  end;
end.
