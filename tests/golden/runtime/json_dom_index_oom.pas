program JsonDomIndexOom;

// Failed index allocations must leave a JSON object searchable and the addition retryable.
uses System.JSON, System.SysUtils, Puy.Runtime;

procedure CheckAddition(ExistingCount: Integer);
begin
  var SawFailure := False;
  for var Budget := 0 to 200 do
  begin
    var Obj := TJSONObject.Create;
    for var I := 1 to ExistingCount do
      Obj.AddPair(IntToStr(I), Int64(I));
    var Name := IntToStr(ExistingCount + 1);
    var Pair := TJSONPair.Create(Name, TJSONNumber.Create(ExistingCount + 1));
    var Failed := False;
    try
      TMemory.SetIsolateLimit(TMemory.IsolateUsed + Budget * 8);
      Obj.AddPair(Pair);
    except
      on EOutOfMemory do Failed := True;
    end;
    TMemory.SetIsolateLimit(0);
    if not Failed then
      Continue;
    SawFailure := True;
    if (Obj.Count <> ExistingCount) or (Obj.Get(Name) <> nil) then
      raise Exception.Create('the failed addition changed the object');
    for var I := 1 to ExistingCount do
      if Obj.Get(IntToStr(I)) <> Obj.Pairs[I - 1] then
        raise Exception.Create('the failed addition broke the index');
    Obj.AddPair(Pair);
    if (Obj.Count <> ExistingCount + 1) or (Obj.Get(Name) <> Pair) then
      raise Exception.Create('the index did not recover on retry');
  end;
  WriteLn(ExistingCount, ' keys, saw allocation failure: ', SawFailure);
end;

begin
  CheckAddition(8);
  CheckAddition(16);
end.
