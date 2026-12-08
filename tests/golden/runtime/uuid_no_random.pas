// puy-test: no-random
program UuidNoRandom;

// Without a source of random numbers, NewV4 and NewV7 raise ENotSupportedException, while the
// functions that need no random numbers still work (stdlib/Puy.Uuid/README.md 4).

uses
  System.SysUtils, Puy.Uuid;

begin
  try
    TUuid.NewV4;
    WriteLn('NewV4: no exception');
  except
    on E: ENotSupportedException do
      WriteLn('NewV4: ', E.ClassName, ': ', E.Message);
  end;
  try
    TUuid.NewV7;
    WriteLn('NewV7: no exception');
  except
    on E: ENotSupportedException do
      WriteLn('NewV7: ', E.ClassName, ': ', E.Message);
  end;
  WriteLn(TUuid.ToString(TUuid.Parse('{0F8FAD5B-D9CB-469F-A165-70867728950E}')));
end.
