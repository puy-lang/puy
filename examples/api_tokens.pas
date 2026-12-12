program ApiTokens;

// Register an account, issue an authenticated API token after login, and use
// the verified token to retrieve the account's encrypted webhook secret.
uses
  Puy.Crypto,
  Puy.Uuid,
  System.NetEncoding,
  System.SysUtils;

const
  Account = 'build-bot';
  DemoPassword = 'example account password';
  DemoWebhookSecret = 'example webhook secret';
  MacAlgorithm = THashAlgorithm.haSHA256;
  EncryptionAlgorithm = TAeadAlgorithm.aaChaCha20Poly1305;

function IssueToken(const Key: TBytes; const Claims: string): string;
begin
  var Body := TNetEncoding.Base64URL.Encode(Claims);
  var Tag := THmac.Compute(MacAlgorithm, Key, TEncoding.UTF8.GetBytes(Body));
  Result := Body + '.' + TNetEncoding.Base64URL.EncodeBytesToString(Tag);
end;

function VerifyToken(const Key: TBytes; const Token: string; out Claims: string): Boolean;
begin
  Claims := '';
  var Separator := Pos('.', Token);
  if (Separator <= 1) or (Separator = Length(Token)) then
    Exit(False);

  var Body := Copy(Token, 1, Separator - 1);
  try
    var EncodedTag := Copy(Token, Separator + 1, Length(Token) - Separator);
    var Tag := TNetEncoding.Base64URL.DecodeStringToBytes(EncodedTag);
    // Accept the exact unpadded encoding emitted by IssueToken.
    if TNetEncoding.Base64URL.EncodeBytesToString(Tag) <> EncodedTag then
      Exit(False);
    // Authenticate the transmitted body with the library's constant-time tag comparison.
    if not THmac.Verify(MacAlgorithm, Key, TEncoding.UTF8.GetBytes(Body), Tag) then
      Exit(False);
    Claims := TNetEncoding.Base64URL.Decode(Body);
    Result := True;
  except
    on E: EEncodingError do
      Result := False;
  end;
end;

begin
  // Keep the sample fast with a smaller cost. Use the default cost for stored passwords.
  var Params := TArgon2Params.Default;
  Params.MemoryKiB := 256;
  Params.Iterations := 1;
  var StoredPasswordHash := TPasswordHash.Hash(DemoPassword, Params);
  var Aead := TAead.Create(EncryptionAlgorithm, TAead.GenerateKey(EncryptionAlgorithm));
  // Bind the sealed secret to its account and purpose with associated data.
  var AssociatedData := TEncoding.UTF8.GetBytes(Account + ':webhook-secret');
  var Sealed := Aead.Encrypt(TEncoding.UTF8.GetBytes(DemoWebhookSecret), AssociatedData);

  var LoggedIn := TPasswordHash.Verify(DemoPassword, StoredPasswordHash);
  WriteLn('Password accepted for ', Account, ': ', LoggedIn);
  if not LoggedIn then
    Halt(1);
  var WrongPasswordRejected := not TPasswordHash.Verify('wrong password', StoredPasswordHash);
  WriteLn('Wrong password rejected: ', WrongPasswordRejected);
  Assert(WrongPasswordRejected, 'A wrong password was accepted');

  var MacKey := TCryptoRandom.Bytes(32);
  var TokenId := TUuid.ToString(TUuid.NewV4);
  var Subject := TokenId + '|account=' + Account;
  var ReadClaims := Subject + '|scope=read';
  var Token := IssueToken(MacKey, ReadClaims);
  WriteLn('Issued token ID: ', TokenId, ' (', Length(Token), ' token characters)');

  var Claims: string;
  var Verified := VerifyToken(MacKey, Token, Claims) and (Claims = ReadClaims);
  WriteLn('Issued token verified: ', Verified);
  if not Verified then
    Halt(1);

  var Secret := TEncoding.UTF8.GetString(Aead.Decrypt(Sealed, AssociatedData));
  var Recovered := Secret = DemoWebhookSecret;
  WriteLn('Webhook secret recovered: ', Recovered, ' (', Length(Sealed), ' sealed bytes)');
  Assert(Recovered, 'The decrypted webhook secret did not match');

  // Attempt to upgrade the scope while keeping the original authentication tag.
  var Tampered := TNetEncoding.Base64URL.Encode(Subject + '|scope=write') +
      Copy(Token, Pos('.', Token), Length(Token));
  var Rejected := not VerifyToken(MacKey, Tampered, Claims);
  WriteLn('Token with changed scope rejected: ', Rejected);
  Assert(Rejected, 'A modified token passed verification');
  Assert(not VerifyToken(MacKey, Token + '=', Claims), 'A padded token passed verification');
end.
