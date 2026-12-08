// puy-test: no-random
program TGuidNoRandom;

// Without a source of random numbers, TGUID.NewGuid and CreateGUID raise
// ENotSupportedException, while the GUIDs that need no random numbers still work
// (stdlib/System/TGUID.md 2).
uses
  System.SysUtils;

var
  G: TGUID;
begin
  try
    G := TGUID.NewGuid;
    WriteLn('NewGuid: no exception');
  except
    on E: ENotSupportedException do
      WriteLn('NewGuid: ', E.ClassName, ': ', E.Message);
  end;
  try
    CreateGUID(G);
    WriteLn('CreateGUID: no exception');
  except
    on E: ENotSupportedException do
      WriteLn('CreateGUID: ', E.ClassName, ': ', E.Message);
  end;
  WriteLn(GUIDToString(StringToGUID('{0F8FAD5B-D9CB-469F-A165-70867728950E}')));
end.
