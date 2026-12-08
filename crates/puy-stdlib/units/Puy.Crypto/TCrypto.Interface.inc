// Comparisons that take the same time wherever the values differ
// (docs/spec/stdlib/Puy.Crypto/README.md 5).

type
  TCrypto = record
  public
    class function SecureEquals(const A, B: TBytes): Boolean; overload; static;
    class function SecureEquals(const A, B: string): Boolean; overload; static;
  end;
