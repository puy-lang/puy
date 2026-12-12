{ TAead }

const
  // The length of a key of either algorithm, in bytes
  AeadKeySize = 32;

constructor TAead.Create(Algorithm: TAeadAlgorithm; const Key: TBytes);
begin
  inherited Create;
  if Length(Key) <> AeadKeySize then
    raise EArgumentException.CreateFmt(
      'Key must be %d bytes, found %d',
      [AeadKeySize, Length(Key)]
    );
  FKey := TAeadKey.Create(Ord(Algorithm), Key);
end;

class function TAead.GenerateKey(Algorithm: TAeadAlgorithm): TBytes;
begin
  Result := RandomBytes(AeadKeySize);
end;

function TAead.Encrypt(const Plain: TBytes): TBytes;
begin
  Result := FKey.Seal(Plain, nil);
end;

function TAead.Encrypt(const Plain, AssociatedData: TBytes): TBytes;
begin
  Result := FKey.Seal(Plain, AssociatedData);
end;

function TAead.Decrypt(const Sealed: TBytes): TBytes;
begin
  Result := Decrypt(Sealed, nil);
end;

function TAead.Decrypt(const Sealed, AssociatedData: TBytes): TBytes;
begin
  var Plain := FKey.Open(Sealed, AssociatedData);
  // One message whatever the cause, so that the failure tells nothing about it
  if not Plain.HasValue then
    raise EAuthenticationError.Create('the data could not be authenticated');
  Result := Plain.Value;
end;
