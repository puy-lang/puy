{ THmac }

constructor THmac.Create(Algorithm: THashAlgorithm; const Key: TBytes);
begin
  inherited Create;
  FState := THmacState.Create(Ord(Algorithm), Key);
end;

procedure THmac.CheckNotFinished;
begin
  if FState = nil then
    raise ECryptoError.Create('the HMAC was finished: create a new THmac');
end;

procedure THmac.Update(const Data: TBytes);
begin
  CheckNotFinished;
  FState.Update(Data);
end;

procedure THmac.Update(const Data: string);
begin
  CheckNotFinished;
  FState.UpdateText(Data);
end;

function THmac.Finish: TBytes;
begin
  CheckNotFinished;
  Result := FState.Finish;
  FState := nil;
end;

class function THmac.Compute(Algorithm: THashAlgorithm; const Key, Data: TBytes): TBytes;
begin
  Result := HmacCompute(Ord(Algorithm), Key, Data);
end;

class function THmac.Verify(Algorithm: THashAlgorithm; const Key, Data, Tag: TBytes): Boolean;
begin
  Result := HmacVerify(Ord(Algorithm), Key, Data, Tag);
end;
