unit Puy.Crypto;

// Cryptography (docs/spec/stdlib/Puy.Crypto/README.md): random numbers for keys and tokens,
// HMAC, the derivation of keys, password hashes, authenticated encryption, signatures and the
// comparison in constant time. The types and the checks of the arguments are here; the
// computation is in Rust (Puy.Crypto.Native, on ring, argon2 and subtle).

interface

uses
  Puy.Crypto.Native,
  System.SysUtils;

type
  // The errors of Puy.Crypto. Wrong arguments raise EArgumentException and
  // EArgumentOutOfRangeException of System.SysUtils instead.
  ECryptoError = class(Exception);
  // Data that does not pass the check of its authentication tag
  EAuthenticationError = class(ECryptoError);

  // The hash of an HMAC and of the derivation of keys
  THashAlgorithm = (haSHA256, haSHA384, haSHA512);

{$I Puy.Crypto/TCryptoRandom.Interface.inc}

{$I Puy.Crypto/THmac.Interface.inc}

{$I Puy.Crypto/TKeyDerivation.Interface.inc}

{$I Puy.Crypto/TPasswordHash.Interface.inc}

{$I Puy.Crypto/TAead.Interface.inc}

{$I Puy.Crypto/TSigningKey.Interface.inc}

{$I Puy.Crypto/TCrypto.Interface.inc}

implementation

uses
  System.NetEncoding;

// The size of the hash of an algorithm, in bytes
function HashSize(Algorithm: THashAlgorithm): Integer;
begin
  case Algorithm of
    THashAlgorithm.haSHA256: Result := 32;
    THashAlgorithm.haSHA384: Result := 48;
  else
    Result := 64;
  end;
end;

{$I Puy.Crypto/TCryptoRandom.Implementation.inc}

{$I Puy.Crypto/THmac.Implementation.inc}

{$I Puy.Crypto/TKeyDerivation.Implementation.inc}

{$I Puy.Crypto/TPasswordHash.Implementation.inc}

{$I Puy.Crypto/TAead.Implementation.inc}

{$I Puy.Crypto/TSigningKey.Implementation.inc}

{$I Puy.Crypto/TCrypto.Implementation.inc}

end.
