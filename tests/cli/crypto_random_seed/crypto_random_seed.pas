program CryptoRandomSeed;

// With the random seed fixed (PUY_RANDOM_SEED in crypto_random_seed.env), Random repeats its
// sequence but TCryptoRandom still reads the OS source on every call
// (docs/spec/stdlib/Puy.Crypto/README.md 2).
uses
  System.SysUtils, Puy.Crypto;

function Hex(const Bytes: TBytes): string;
begin
  Result := '';
  for var B in Bytes do
    Result := Result + IntToHex(B, 2);
end;

begin
  var A := TCryptoRandom.Bytes(32);
  var B := TCryptoRandom.Bytes(32);
  WriteLn('Bytes differ: ', Hex(A) <> Hex(B));
  WriteLn('Token differ: ', TCryptoRandom.Token <> TCryptoRandom.Token);
  WriteLn('UInt64 differ: ', TCryptoRandom.UInt64 <> TCryptoRandom.UInt64);
end.
