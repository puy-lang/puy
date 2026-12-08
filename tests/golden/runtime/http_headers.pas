program http_headers;

// Headers keep order and spelling, match ASCII case and invalidate changed enumerations.
uses System.SysUtils, System.Classes, Puy.Net.Http;

procedure Show(const H: THttpHeaders);
begin
  WriteLn('count ', H.Count);
  for var Header in H do
    WriteLn(Header.Name, '=[', Header.Value, ']');
end;

begin
  var H := THttpHeaders.Create;
  H.Add('X-Foo', ' first ');
  H.Add('X-Middle', 'v');
  H.Add('x-FOO', 'second,still one');
  H.Add('X-Last', '');
  Show(H);
  WriteLn(H.Contains('x-foo'), ' ', H.Contains('other'), ' [', H.Value('x-foo'), '] [', H.Value('none'), ']');
  for var V in H.Values('X-FOO') do
    WriteLn('value [', V, ']');
  WriteLn('missing ', Length(H.Values('none')));
  WriteLn(H.Names[1], '=', H.Items[1]);
  var It := H.GetEnumerator;
  WriteLn(It.MoveNext, ' ', It.Current.Name);
  H.SetValue('X-FOO', 'updated');
  try
    It.MoveNext;
  except
    on E: EInvalidOperation do WriteLn(E.ClassName, ': ', E.Message);
  end;
  Show(H);
  H.Remove('X-MIDDLE');
  H.Remove('missing');
  H.SetValue('Added', ' v ');
  Show(H);
  try
    WriteLn(H.Items[3]);
  except
    on E: EArgumentOutOfRangeException do WriteLn(E.ClassName, ': ', E.Message);
  end;
  H.Clear;
  try
    WriteLn(H.Names[0]);
  except
    on E: EArgumentOutOfRangeException do WriteLn(E.ClassName, ': ', E.Message);
  end;
  var NameList: TArray<string> := ['', 'X Y', 'X:Foo', 'é'];
  for var Name in NameList do
    try
      H.Add(Name, 'value');
    except
      on E: EArgumentException do WriteLn(E.ClassName, ': ', E.Message);
    end;
  // The look-ups check the name only when no field has it: an invalid name still raises on
  // headers that are not empty
  H.Add('X-Foo', 'bar');
  for var Name in NameList do
  begin
    try
      H.Contains(Name);
    except
      on E: EArgumentException do WriteLn('Contains: ', E.ClassName, ': ', E.Message);
    end;
    try
      H.Value(Name);
    except
      on E: EArgumentException do WriteLn('Value: ', E.ClassName, ': ', E.Message);
    end;
    try
      H.Values(Name);
    except
      on E: EArgumentException do WriteLn('Values: ', E.ClassName, ': ', E.Message);
    end;
  end;
  H.Clear;
  var VList: TArray<Char> := [#0, #13, #10];
  for var V in VList do
    try
      H.SetValue('X-Foo', string(V));
    except
      on E: EArgumentException do WriteLn(E.ClassName, ': ', E.Message);
    end;
end.
