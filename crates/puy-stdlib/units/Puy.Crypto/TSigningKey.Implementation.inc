// Raises ECryptoError when a key could not be read, with the reason Rust gives
procedure CheckKeyRead(const Reason: string);
begin
  if Reason <> '' then
    raise ECryptoError.Create('the key could not be read: ' + Reason);
end;

{ TVerifyingKey }

constructor TVerifyingKey.Create(Algorithm: TSignatureAlgorithm; Key: TVerifierState);
begin
  inherited Create;
  CheckKeyRead(Key.Error);
  FAlgorithm := Algorithm;
  FKey := Key;
end;

class function TVerifyingKey.FromSpki(
  Algorithm: TSignatureAlgorithm;
  const Der: TBytes
): TVerifyingKey;
begin
  Result := TVerifyingKey.Create(Algorithm, VerifierFromSpki(Ord(Algorithm), Der));
end;

class function TVerifyingKey.FromPem(
  Algorithm: TSignatureAlgorithm;
  const Pem: string
): TVerifyingKey;
begin
  Result := TVerifyingKey.Create(Algorithm, VerifierFromPem(Ord(Algorithm), Pem));
end;

class function TVerifyingKey.FromRaw(
  Algorithm: TSignatureAlgorithm;
  const Bytes: TBytes
): TVerifyingKey;
begin
  Result := TVerifyingKey.Create(Algorithm, VerifierFromRaw(Ord(Algorithm), Bytes));
end;

function TVerifyingKey.Verify(const Message, Signature: TBytes): Boolean;
begin
  Result := FKey.Verify(Message, Signature);
end;

function TVerifyingKey.ExportSpki: TBytes;
begin
  Result := FKey.ExportSpki;
end;

function TVerifyingKey.ExportPem: string;
begin
  Result := FKey.ExportPem;
end;

{ TSigningKey }

constructor TSigningKey.Create(Algorithm: TSignatureAlgorithm; Key: TSignerState);
begin
  inherited Create;
  CheckKeyRead(Key.Error);
  FAlgorithm := Algorithm;
  FKey := Key;
end;

class function TSigningKey.Generate(Algorithm: TSignatureAlgorithm): TSigningKey;
begin
  if Algorithm >= TSignatureAlgorithm.saRsaPkcs1Sha256 then
    raise ENotSupportedException.Create(
      'RSA keys cannot be generated: read a key made elsewhere with FromPkcs8 or FromPem'
    );
  Result := TSigningKey.Create(Algorithm, SignerGenerate(Ord(Algorithm)));
end;

class function TSigningKey.FromPkcs8(
  Algorithm: TSignatureAlgorithm;
  const Der: TBytes
): TSigningKey;
begin
  Result := TSigningKey.Create(Algorithm, SignerFromPkcs8(Ord(Algorithm), Der));
end;

class function TSigningKey.FromPem(
  Algorithm: TSignatureAlgorithm;
  const Pem: string
): TSigningKey;
begin
  Result := TSigningKey.Create(Algorithm, SignerFromPem(Ord(Algorithm), Pem));
end;

function TSigningKey.Sign(const Message: TBytes): TBytes;
begin
  Result := FKey.Sign(Message);
end;

function TSigningKey.PublicKey: TVerifyingKey;
begin
  Result := TVerifyingKey.FromRaw(FAlgorithm, FKey.PublicKey);
end;

function TSigningKey.ExportPkcs8: TBytes;
begin
  Result := FKey.ExportPkcs8;
end;

function TSigningKey.ExportPem: string;
begin
  Result := FKey.ExportPem;
end;
