// Random bytes and numbers for keys, nonces and tokens, read from the isolate's source of random
// numbers on every call (docs/spec/stdlib/Puy.Crypto/README.md 2). PUY_RANDOM_SEED, RandSeed and
// the seed of `puy test` do not touch them.

type
  TCryptoRandom = record
  public
    class procedure Fill(var Buffer: TBytes); static;
    class function Bytes(Count: Integer): TBytes; static;
    class function UInt64: UInt64; static;
    class function Range(MinValue, MaxValue: Int64): Int64; static;
    class function Token(ByteCount: Integer = 32): string; static;
  end;
