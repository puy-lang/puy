program JsonDomParse;

// Parse each input form and exercise path lookup, exact numeric conversions and depth limits.
uses System.JSON, System.JSON.Writers, System.SysUtils, System.Classes, System.Math;

type
  TSmall = 0..9;

procedure ShowNumericErrors;
begin
  try
    TJSONNumber.Create('1.0').AsType<Integer>;
  except
    on E: EJSONException do WriteLn(E.Message);
  end;
  try
    WriteLn(TJSONNumber.Create('2147483648').AsInt);
  except
    on E: EJSONException do WriteLn(E.Message);
  end;
  try
    WriteLn(TJSONNumber.Create('9223372036854775808').AsInt64);
  except
    on E: EJSONException do WriteLn(E.Message);
  end;
  try
    WriteLn(TJSONNumber.Create('18446744073709551616').AsUInt64);
  except
    on E: EJSONException do WriteLn(E.Message);
  end;
  try
    WriteLn(TJSONNumber.Create('1e400').AsDouble);
  except
    on E: EJSONException do WriteLn(E.Message);
  end;
  try
    TJSONNumber.Create('1e39').AsType<Single>;
  except
    on E: EJSONException do WriteLn(E.Message);
  end;
  try
    WriteLn(TJSONNumber.Create('0.12345').AsCurrency);
  except
    on E: EJSONException do WriteLn(E.Message);
  end;
  try
    WriteLn(TJSONNumber.Create('922337203685477.5808').AsCurrency);
  except
    on E: EJSONException do WriteLn(E.Message);
  end;
  try
    WriteLn(TJSONNumber.Create('1e-999999999999999999999').AsCurrency);
  except
    on E: EJSONException do WriteLn(E.Message);
  end;
  try
    TJSONNumber.Create('1 ');
  except
    on E: EJSONException do WriteLn(E.Message);
  end;
  try
    TJSONNumber.Create(NaN);
  except
    on E: EJSONException do WriteLn(E.Message);
  end;
end;

begin
  var Root := TJSONValue.Parse('{"data":[true,false,null,"text",1.50,-0,1E+2], "a.b":{"q''r":5}}');
  var Obj := Root.AsType<TJSONObject>;
  var Data := Obj.GetValue<TJSONArray>('data');
  WriteLn('named overload: ', Obj.GetValue('data') = Data);
  WriteLn('classes: ', Root is TJSONObject, ' ', Data is TJSONArray, ' ',
    Data[0] is TJSONTrue, ' ', Data[1] is TJSONFalse, ' ', Data[2] is TJSONNull, ' ',
    Data[3] is TJSONString, ' ', Data[4] is TJSONNumber);
  WriteLn(Root.ToJSON);
  WriteLn('quoted: ', Root.GetValue<Byte>('["a.b"][''q\''r'']'), ' ',
    Root.GetValue<Integer>('[''a.b'']["q''r"]'));
  WriteLn('lookup: ', Root.FindValue('') = Root, ' ', Root.FindValue('Data') = nil, ' ',
    Root.FindValue('data[999999999999999999]') = nil, ' ',
    Root.FindValue('data[0].x') = nil, ' ', Root.FindValue('data') = Data);
  WriteLn('identity: ', Data.AsType<TJSONValue> = Data, ' ',
    Data[0].AsType<TJSONBool> = Data[0]);
  WriteLn('converted: ', Data[0].AsType<Boolean>, ' ', Data[0].AsType<string>, ' ',
    Data[3].AsType<string>, ' ', Data[4].AsType<string>, ' ',
    FloatToStr(Data[4].AsType<Single>), ' ', FloatToStr(Data[6].AsType<Double>), ' ',
    Data[5].AsType<Int64>);
  var Number := TJSONNumber.Create('18446744073709551615');
  WriteLn('integers: ', Number.IsInteger, ' ', Number.AsUInt64, ' ', Number.AsType<UInt64>, ' ',
    TJSONNumber.Create('2147483647').AsInt, ' ', TJSONNumber.Create('-9223372036854775808').AsInt64, ' ',
    TJSONValue.Parse('4294967295').AsType<Cardinal>, ' ', TJSONNumber.Create('-0').AsUInt64);
  WriteLn('fractions: ', TJSONNumber(Data[4]).IsInteger, ' ', TJSONNumber(Data[6]).IsInteger,
    ' ', FloatToStr(TJSONValue.Parse('1e-400').AsType<Double>));
  WriteLn('currency: ', TValue.From<Currency>(TJSONValue.Parse('12345e-4').AsType<Currency>).ToString,
    ' ', TValue.From<Currency>(TJSONNumber.Create('1.50000').AsCurrency).ToString,
    ' ', TValue.From<Currency>(TJSONNumber.Create('1e2').AsCurrency).ToString,
    ' ', TJSONNumber.Create(TJSONNumber.Create('-922337203685477.5808').AsCurrency).ToJSON,
    ' ', TJSONNumber.Create(TJSONNumber.Create('922337203685477.5807').AsCurrency).ToJSON,
    ' ', TJSONNumber.Create(TJSONNumber.Create('0e999999999999999999999').AsCurrency).ToJSON);
  WriteLn('constructors: ', TJSONNumber.Create(Integer(123)).Value, ' ',
    TJSONNumber.Create(High(UInt64)).Value, ' ', TJSONBool.Create(True) is TJSONTrue);
  ShowNumericErrors;
  var SubrangeRejected := False;
  try
    TJSONValue.Parse('5').AsType<TSmall>;
  except
    on E: EJSONException do
    begin
      SubrangeRejected := True;
      WriteLn(E.Message);
    end;
  end;
  WriteLn('subrange rejected: ', SubrangeRejected);

  var N := 99;
  WriteLn('try: ', Root.TryGetValue<Integer>('["a.b"]["q''r"]', N), ' ', N);
  WriteLn('try incompatible: ', Root.TryGetValue<Integer>('data[0]', N), ' ', N);
  N := 99;
  WriteLn('try absent: ', Root.TryGetValue<Integer>('absent', N), ' ', N);
  N := 99;
  WriteLn('try invalid: ', Root.TryGetValue<Integer>('absent[', N), ' ', N);
  WriteLn('try self: ', Data[5].TryGetValue<Integer>(N), ' ', N);
  try
    Root.FindValue('data[00]');
  except
    on E: EJSONException do WriteLn(E.Message);
  end;
  try
    Root.FindValue('["a.b"][''unclosed]');
  except
    on E: EJSONException do WriteLn(E.Message);
  end;
  try
    Root.GetValue<string>('absent');
  except
    on E: EJSONException do WriteLn(E.Message);
  end;
  try
    Data[3].AsType<Integer>;
  except
    on E: EJSONException do WriteLn(E.Message);
  end;
  WriteLn('date as Double: ', FloatToStr(Data[4].AsType<TDateTime>));
  try
    Data[3].AsType<TDateTime>;
  except
    on E: EJSONException do WriteLn(E.Message);
  end;
  try
    TJSONValue.Parse('300').AsType<Byte>;
  except
    on E: EJSONException do WriteLn(E.Message);
  end;

  var Bytes: TBytes := [$EF, $BB, $BF, $5B, $32, $5D];
  WriteLn('bytes: ', TJSONValue.Parse(Bytes).ToJSON, ' ',
    TJSONObject.ParseJSONValue(Bytes, 3).ToJSON);
  var Options := TJSONParseOptions.Default;
  Options.MaxBytes := 1;
  WriteLn('bytes options: ', TJSONValue.Parse(Bytes, Options).ToJSON);
  var Stream := TBytesStream.Create(Bytes);
  Stream.Position := 3;
  WriteLn('stream: ', TJSONValue.Parse(Stream).ToJSON, ' ', Stream.Position);
  Stream.Position := 3;
  try
    TJSONValue.Parse(Stream, Options);
  except
    on E: EJSONParseException do WriteLn(E.Message);
  end;
  var InvalidBytes: TBytes := [$FF];
  WriteLn('invalid bytes: ', TJSONObject.ParseJSONValue(InvalidBytes) = nil, ' ',
    TJSONObject.ParseJSONValue(Bytes, Length(Bytes)) = nil);
  try
    TJSONObject.ParseJSONValue(Bytes, -1);
  except
    on E: ERangeError do WriteLn(E.Message);
  end;
  WriteLn('compat: ', TJSONObject.ParseJSONValue('true', True) is TJSONTrue, ' ',
    TJSONObject.ParseJSONValue('false') is TJSONFalse, ' ', TJSONObject.ParseJSONValue('true 0') = nil);
  try
    TJSONObject.ParseJSONValue('true 0', False, True);
  except
    on E: EJSONParseException do WriteLn(E.Message);
  end;

  var Duplicate := '{"outer":{"key":1,"keep":0,"key":2}}';
  try
    TJSONValue.Parse(Duplicate);
  except
    on E: EJSONParseException do WriteLn(E.Path, ' ', E.Line, ':', E.Column, ' ', E.Message);
  end;
  WriteLn('compat duplicate: ', TJSONObject.ParseJSONValue(Duplicate) = nil);
  Options := TJSONParseOptions.Default;
  Options.DuplicateKeys := TJSONDuplicateKeys.dkLastWins;
  WriteLn('last wins: ', TJSONValue.Parse(Duplicate, Options).ToJSON);
  Options.MaxDepth := 1;
  try
    TJSONValue.Parse('[[]]', Options);
  except
    on E: EJSONParseException do WriteLn(E.Message);
  end;

  var Depth512 := StringOfChar('[', 512) + '0' + StringOfChar(']', 512);
  var Deep := TJSONValue.Parse(Depth512);
  WriteLn('max depth: ', Deep.Clone.ToJSON = Depth512);
  var Cycle := TJSONArray.Create;
  Cycle.AddElement(Cycle);
  try
    Cycle.ToJSON;
  except
    on E: EJSONException do WriteLn(E.Message);
  end;
  try
    Cycle.Clone;
  except
    on E: EJSONException do WriteLn(E.Message);
  end;
  var Writer := TJsonTextWriter.Create;
  Writer.MaxDepth := 513;
  try
    Cycle.WriteTo(Writer);
  except
    on E: EJSONException do WriteLn(E.Message);
  end;
  Cycle.Remove(0);
end.
