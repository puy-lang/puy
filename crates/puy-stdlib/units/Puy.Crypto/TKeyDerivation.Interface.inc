// The derivation of keys: HKDF (RFC 5869) and PBKDF2 (RFC 8018)
// (docs/spec/stdlib/Puy.Crypto/README.md 4). PBKDF2 is for formats that need it: to store
// passwords, use TPasswordHash.

type
  TKeyDerivation = record
  public
    class function Hkdf(
      Algorithm: THashAlgorithm;
      const Salt, InputKey, Info: TBytes;
      Length: Integer
    ): TBytes; static;
    class function Pbkdf2(
      Algorithm: THashAlgorithm;
      const Password: string;
      const Salt: TBytes;
      Iterations, Length: Integer
    ): TBytes; overload; static;
    class function Pbkdf2(
      Algorithm: THashAlgorithm;
      const Password, Salt: TBytes;
      Iterations, Length: Integer
    ): TBytes; overload; static;
  end;
