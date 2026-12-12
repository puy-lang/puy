// Password hashes: Argon2id in PHC strings (docs/spec/stdlib/Puy.Crypto/README.md 10). The
// defaults are enough for most programs; TArgon2Params changes the costs, the lengths and adds
// a secret (a pepper) for those that need it. The hash is computed on the host's pool of threads.

type
  TArgon2Params = record
    // The memory, in KiB (m): 8 * Parallelism up to 1048576 (1 GiB)
    MemoryKiB: Integer;
    // The number of passes (t): 1 to 100
    Iterations: Integer;
    // The number of lanes (p): 1 to 16
    Parallelism: Integer;
    // The length of the random salt, in bytes: 16 to 64
    SaltLength: Integer;
    // The length of the hash, in bytes: 16 to 64
    HashLength: Integer;
    // A secret key (a pepper) mixed into the hash and not written in the string; empty for none
    Secret: TBytes;
    // Argon2id with m=19456, t=2, p=1, a salt of 16 bytes, a hash of 32 bytes and no secret
    class function Default: TArgon2Params; static;
  end;

  TPasswordHash = record
  public
    class function Hash(const Password: string): string; overload; static;
    class function Hash(const Password: string; const Params: TArgon2Params): string;
        overload; static;
    class function Verify(const Password, Encoded: string): Boolean; overload; static;
    class function Verify(const Password, Encoded: string; const Params: TArgon2Params): Boolean;
        overload; static;
    class function NeedsRehash(const Encoded: string): Boolean; overload; static;
    class function NeedsRehash(const Encoded: string; const Params: TArgon2Params): Boolean;
        overload; static;
  end;
