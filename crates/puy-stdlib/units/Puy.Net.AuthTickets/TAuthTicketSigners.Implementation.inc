// Whether S is the name of an algorithm: 1 to 16 of a-z, 0-9 and '-'.
function IsTicketAlgorithmName(const S: string): Boolean;
begin
  if (Length(S) < 1) or (Length(S) > 16) then
    Exit(False);
  for var C in S do
    if not (C in ['a'..'z', '0'..'9', '-']) then
      Exit(False);
  Result := True;
end;

// Whether S is the name of a key: 1 to 32 of A-Z, a-z, 0-9, '_' and '-'.
function IsTicketKeyId(const S: string): Boolean;
begin
  if (Length(S) < 1) or (Length(S) > 32) then
    Exit(False);
  for var C in S do
    if not (C in ['A'..'Z', 'a'..'z', '0'..'9', '_', '-']) then
      Exit(False);
  Result := True;
end;

procedure CheckTicketAlgorithm(const Caller, Algorithm: string);
begin
  if not IsTicketAlgorithmName(Algorithm) then
    raise EArgumentException.CreateFmt(
      '%s: the algorithm name ''%s'' is not 1 to 16 of a-z, 0-9 and ''-''',
      [Caller, Algorithm]
    );
end;

procedure CheckTicketKeyId(const Caller, KeyId: string);
begin
  if not IsTicketKeyId(KeyId) then
    raise EArgumentException.CreateFmt(
      '%s: the key id ''%s'' is not 1 to 32 of letters, digits, ''_'' and ''-''',
      [Caller, KeyId]
    );
end;

type
  THmacTicketSigner = class(TRefObject, IAuthTicketSigner)
  private
    FHash: THashAlgorithm;
    FAlgorithm: string;
    FKeyId: string;
    FKey: TBytes;
  public
    constructor Create(Hash: THashAlgorithm; const KeyId: string; const Key: TBytes);
    function Algorithm: string;
    function KeyId: string;
    function CanSign: Boolean;
    function Sign(const Data: TBytes): TBytes;
    function Verify(const Data, Signature: TBytes): Boolean;
  end;

  TEd25519TicketSigner = class(TRefObject, IAuthTicketSigner)
  private
    FKeyId: string;
    // nil for a signer that can only check
    FSigning: TSigningKey;
    FVerifying: TVerifyingKey;
  public
    constructor Create(
      const KeyId: string;
      const Signing: TSigningKey;
      const Verifying: TVerifyingKey
    );
    function Algorithm: string;
    function KeyId: string;
    function CanSign: Boolean;
    function Sign(const Data: TBytes): TBytes;
    function Verify(const Data, Signature: TBytes): Boolean;
  end;

{ THmacTicketSigner }

constructor THmacTicketSigner.Create(
  Hash: THashAlgorithm;
  const KeyId: string;
  const Key: TBytes
);
begin
  inherited Create;
  FHash := Hash;
  // The name of the algorithm and the size of its hash in bytes
  var Size: Integer;
  case Hash of
    THashAlgorithm.haSHA256:
    begin
      FAlgorithm := 'hs256';
      Size := 32;
    end;
    THashAlgorithm.haSHA384:
    begin
      FAlgorithm := 'hs384';
      Size := 48;
    end;
  else
    FAlgorithm := 'hs512';
    Size := 64;
  end;
  FKeyId := KeyId;
  // The key of the tickets alone, so that a key shared with other uses (the signature of
  // cookies) signs nothing of theirs
  FKey := TKeyDerivation.Hkdf(
    Hash,
    nil,
    Key,
    TEncoding.UTF8.GetBytes('puy-ticket'#10 + KeyId),
    Size
  );
end;

function THmacTicketSigner.Algorithm: string;
begin
  Result := FAlgorithm;
end;

function THmacTicketSigner.KeyId: string;
begin
  Result := FKeyId;
end;

function THmacTicketSigner.CanSign: Boolean;
begin
  Result := True;
end;

function THmacTicketSigner.Sign(const Data: TBytes): TBytes;
begin
  Result := THmac.Compute(FHash, FKey, Data);
end;

function THmacTicketSigner.Verify(const Data, Signature: TBytes): Boolean;
begin
  Result := THmac.Verify(FHash, FKey, Data, Signature);
end;

{ TEd25519TicketSigner }

constructor TEd25519TicketSigner.Create(
  const KeyId: string;
  const Signing: TSigningKey;
  const Verifying: TVerifyingKey
);
begin
  inherited Create;
  FKeyId := KeyId;
  FSigning := Signing;
  FVerifying := Verifying;
end;

function TEd25519TicketSigner.Algorithm: string;
begin
  Result := 'ed25519';
end;

function TEd25519TicketSigner.KeyId: string;
begin
  Result := FKeyId;
end;

function TEd25519TicketSigner.CanSign: Boolean;
begin
  Result := FSigning <> nil;
end;

function TEd25519TicketSigner.Sign(const Data: TBytes): TBytes;
begin
  if FSigning = nil then
    raise EInvalidOperation.CreateFmt(
      'the ed25519 signer ''%s'' has only a public key and cannot sign',
      [FKeyId]
    );
  Result := FSigning.Sign(Data);
end;

function TEd25519TicketSigner.Verify(const Data, Signature: TBytes): Boolean;
begin
  Result := FVerifying.Verify(Data, Signature);
end;

{ TAuthTicketSigners }

class function TAuthTicketSigners.Hmac(
  Algorithm: THashAlgorithm;
  const KeyId: string;
  const Key: TBytes
): IAuthTicketSigner;
begin
  CheckTicketKeyId('TAuthTicketSigners.Hmac', KeyId);
  if Length(Key) < 32 then
    raise EArgumentException.CreateFmt(
      'TAuthTicketSigners.Hmac: the key has %d bytes, fewer than 32',
      [Length(Key)]
    );
  Result := THmacTicketSigner.Create(Algorithm, KeyId, Key);
end;

class function TAuthTicketSigners.Ed25519(
  const KeyId: string;
  const Key: TSigningKey
): IAuthTicketSigner;
begin
  CheckTicketKeyId('TAuthTicketSigners.Ed25519', KeyId);
  if (Key = nil) or (Key.Algorithm <> TSignatureAlgorithm.saEd25519) then
    raise EArgumentException.Create('TAuthTicketSigners.Ed25519: the key is not an Ed25519 key');
  Result := TEd25519TicketSigner.Create(KeyId, Key, Key.PublicKey);
end;

class function TAuthTicketSigners.Ed25519(
  const KeyId: string;
  const Key: TVerifyingKey
): IAuthTicketSigner;
begin
  CheckTicketKeyId('TAuthTicketSigners.Ed25519', KeyId);
  if (Key = nil) or (Key.Algorithm <> TSignatureAlgorithm.saEd25519) then
    raise EArgumentException.Create('TAuthTicketSigners.Ed25519: the key is not an Ed25519 key');
  Result := TEd25519TicketSigner.Create(KeyId, nil, Key);
end;
