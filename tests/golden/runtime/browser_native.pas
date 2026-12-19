program BrowserNative;

// Puy.Browser outside the browser (docs/spec/stdlib/Puy.Browser/README.md): Expose checks its
// arguments, Run raises ENotSupportedException because the host takes no calls from JavaScript,
// Stop does nothing, and TJSONBytes is a TJSONString whose text is the Base64 of its bytes.

uses
  Puy.Browser,
  System.JSON,
  System.SysUtils;

function Nothing(const Args: TJSONArray): TJSONValue;
begin
  Result := nil;
end;

begin
  TBrowser.Expose('nothing', Nothing);
  // The same name again replaces the function
  TBrowser.Expose('nothing', Nothing);
  try
    TBrowser.Expose('', Nothing);
  except
    on E: Exception do
      WriteLn(E.ClassName, ': ', E.Message);
  end;
  try
    TBrowser.Expose('nil', nil);
  except
    on E: Exception do
      WriteLn(E.ClassName, ': ', E.Message);
  end;
  try
    TBrowser.Run;
  except
    on E: Exception do
      WriteLn(E.ClassName, ': ', E.Message);
  end;
  TBrowser.Stop;

  var B := TJSONBytes.Create([104, 105, 255]);
  WriteLn(B is TJSONString, ' ', B.Value, ' ', Length(B.Bytes));
  var Obj := TJSONObject.Create.AddPair('data', B);
  WriteLn(Obj.ToJSON);
  // A copy is a plain string
  WriteLn(Obj.Clone.ToJSON, ' ', (Obj.Clone as TJSONObject).GetValue('data').ClassName);
  WriteLn(TJSONBytes.Create(nil).ToJSON);
end.
