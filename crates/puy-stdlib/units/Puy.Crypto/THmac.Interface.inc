// HMAC with SHA-2 (RFC 2104; docs/spec/stdlib/Puy.Crypto/README.md 3). The key stays in Rust.

type
  THmac = class(TRefObject)
  private
    // nil once Finish has been called
    FState: THmacState;
    procedure CheckNotFinished;
  public
    constructor Create(Algorithm: THashAlgorithm; const Key: TBytes);
    procedure Update(const Data: TBytes); overload;
    procedure Update(const Data: string); overload;
    function Finish: TBytes;
    class function Compute(Algorithm: THashAlgorithm; const Key, Data: TBytes): TBytes; static;
    // Compares in constant time: check a tag with this, not with `=` on the bytes
    class function Verify(Algorithm: THashAlgorithm; const Key, Data, Tag: TBytes): Boolean;
        static;
  end;
