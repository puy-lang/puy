constructor TTlsTrust.Create;
begin
  inherited Create;
  FData := TTlsTrustData.Create;
end;

constructor TTlsTrust.CreateWith(const Data: TTlsTrustData);
begin
  inherited Create;
  FData := Data;
end;

procedure TTlsTrust.AddCertificates(const Pem: string);
begin
  FData.AddCertificates(Pem);
end;

procedure TTlsTrust.AddCertificatesFromFile(const Path: string);
begin
  FData.AddCertificates(TFile.ReadAllText(Path));
end;

procedure TTlsTrust.ExcludeCertificate(const Sha256: string);
begin
  FData.ExcludeCertificate(Sha256);
end;

procedure TTlsTrust.ExcludePublicKey(const Sha256: string);
begin
  FData.ExcludePublicKey(Sha256);
end;

procedure TTlsTrust.ReplaceWith(const Pem: string);
begin
  FData.ReplaceWith(Pem);
end;

procedure TTlsTrust.ReplaceWithBundled;
begin
  FData.ReplaceWithBundled;
end;

class procedure TTlsTrust.SetDefault(const Trust: TTlsTrust);
begin
  if Trust = nil then
    raise EArgumentNilException.Create('TTlsTrust.SetDefault: the trust is nil');
  Trust.FData.StoreDefault;
end;

class function TTlsTrust.Default: TTlsTrust;
begin
  Result := TTlsTrust.CreateWith(TTlsTrustData.LoadDefault);
end;
