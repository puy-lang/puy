// Authenticated encryption with a random nonce (docs/spec/stdlib/Puy.Crypto/README.md 9). The key
// stays in Rust. Encrypt returns nonce || ciphertext || tag; there is no way to pass a nonce.

type
  TAeadAlgorithm = (aaAes256Gcm, aaChaCha20Poly1305);

  TAead = class(TRefObject)
  private
    FKey: TAeadKey;
  public
    constructor Create(Algorithm: TAeadAlgorithm; const Key: TBytes);
    class function GenerateKey(Algorithm: TAeadAlgorithm): TBytes; static;
    function Encrypt(const Plain: TBytes): TBytes; overload;
    function Encrypt(const Plain, AssociatedData: TBytes): TBytes; overload;
    function Decrypt(const Sealed: TBytes): TBytes; overload;
    function Decrypt(const Sealed, AssociatedData: TBytes): TBytes; overload;
  end;
