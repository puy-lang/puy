program JsonDomParseLarge;

// Parsed objects and arrays behave like built ones: lookups past the keys searched in order,
// the last of duplicate keys, removal, the identity of a key's TJSONString, and cloning.
uses System.SysUtils, System.JSON;

begin
  var Text: string := '{';
  for var I := 1 to 20 do
  begin
    if I > 1 then
      Text := Text + ',';
    Text := Text + '"k' + IntToStr(I) + '":' + IntToStr(I * 10);
  end;
  Text := Text + ',"list":[1,2,3,4,5,6,7,8,9,10]}';
  var Obj := TJSONValue.Parse(Text) as TJSONObject;
  WriteLn('count ', Obj.Count, ', k1 ', Obj.GetValue('k1').Value, ', k17 ',
    Obj.GetValue('k17').Value, ', missing ', Obj.GetValue('k99') = nil);
  WriteLn('same key string: ', Obj.Pairs[3].JsonString = Obj.Pairs[3].JsonString, ' ',
    Obj.Pairs[3].JsonString.Value);
  var Removed := Obj.RemovePair('k5');
  WriteLn('removed ', Removed.JsonString.Value, '=', Removed.JsonValue.Value, ', count ',
    Obj.Count, ', k6 ', Obj.GetValue('k6').Value, ', pair 4 ', Obj.Pairs[4].JsonString.Value);
  Obj.AddPair('k5', TJSONNumber.Create(Int64(55)));
  WriteLn('added back: ', Obj.GetValue('k5').Value, ' at ', Obj.Pairs[Obj.Count - 1].JsonString.Value);
  var List := Obj.GetValue('list') as TJSONArray;
  var Element := List.Remove(0);
  WriteLn('array: removed ', Element.Value, ', count ', List.Count, ', first ', List[0].Value,
    ', last ', List[List.Count - 1].Value);
  List.Add('x');
  WriteLn('array: ', List.ToJSON);
  var Copy := Obj.Clone as TJSONObject;
  WriteLn('clone: ', Copy.ToJSON = Obj.ToJSON, ' ', Copy.GetValue('k20').Value);

  var Options := TJSONParseOptions.Default;
  Options.DuplicateKeys := TJSONDuplicateKeys.dkLastWins;
  var Dup := TJSONValue.Parse(Text.Replace('"list"', '"k3"'), Options) as TJSONObject;
  WriteLn('last wins: count ', Dup.Count, ', k3 ', Dup.GetValue('k3').ToJSON, ', at ',
    Dup.Pairs[2].JsonString.Value);
  WriteLn(Dup.ToJSON);
end.
