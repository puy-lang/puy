program CborFuzzDriver;

// Read a Currency member or skip an unknown member with an arbitrary CBOR value.
uses
  Puy.Cbor,
  Puy.Serialization,
  System.SysUtils;

type
  TEnvelope = record
    c: Currency;
  end;

begin
  var Hex := ParamStr(2);
  var Item: TBytes;
  SetLength(Item, 3 + Length(Hex) div 2);
  Item[0] := $A1;
  Item[1] := $61;
  Item[2] := Byte(Ord(ParamStr(3)[1]));
  for var I := 3 to High(Item) do
    Item[I] := Byte(StrToInt('$' + Copy(Hex, 2 * (I - 3) + 1, 2)));

  var Accepted := True;
  try
    TCbor.Deserialize<TEnvelope>(Item);
  except
    on E: ESerializationError do
      Accepted := False;
  end;
  var Expected := ParamStr(1);
  if ((Expected = 'valid') and not Accepted) or ((Expected = 'invalid') and Accepted) then
    raise Exception.Create('unexpected CBOR result for ' + Hex);
end.
