program CryptoAeadNonce;

// TAead.Encrypt draws a new nonce from the OS source on every call, so the same plaintext
// encrypts differently each time, even with the random seed fixed (PUY_RANDOM_SEED in
// crypto_aead_nonce.env; docs/spec/stdlib/Puy.Crypto/README.md 9).
uses
  System.SysUtils, Puy.Crypto;

function Hex(const Bytes: TBytes): string;
begin
  Result := '';
  for var B in Bytes do
    Result := Result + IntToHex(B, 2);
end;

begin
  for var A := Low(TAeadAlgorithm) to High(TAeadAlgorithm) do
  begin
    var Aead := TAead.Create(A, TAead.GenerateKey(A));
    var Plain := TEncoding.UTF8.GetBytes('the same message');
    var First := Aead.Encrypt(Plain);
    var Second := Aead.Encrypt(Plain);
    WriteLn(Ord(A), ': outputs differ ', Hex(First) <> Hex(Second), ', nonces differ ',
      Hex(Copy(First, 0, 12)) <> Hex(Copy(Second, 0, 12)), ', both decrypt ',
      (Hex(Aead.Decrypt(First)) = Hex(Plain)) and (Hex(Aead.Decrypt(Second)) = Hex(Plain)));
  end;
  WriteLn('keys differ: ', Hex(TAead.GenerateKey(TAeadAlgorithm.aaAes256Gcm)) <>
    Hex(TAead.GenerateKey(TAeadAlgorithm.aaAes256Gcm)));
end.
