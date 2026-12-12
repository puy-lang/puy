// Signatures (docs/spec/stdlib/Puy.Crypto/README.md 11): Ed25519, ECDSA on P-256 and P-384 with
// the fixed-length signatures of JWT (r || s), and RSA with PKCS#1 v1.5 or PSS. Private keys are
// read from PKCS#8 and PEM and stay in Rust; public keys are read from SPKI, PEM and their raw
// form. Verify answers False for a wrong signature; a key that cannot be read raises ECryptoError.

type
  TSignatureAlgorithm = (
    saEd25519,
    saEcdsaP256Sha256,
    saEcdsaP384Sha384,
    saRsaPkcs1Sha256,
    saRsaPkcs1Sha384,
    saRsaPkcs1Sha512,
    saRsaPssSha256,
    saRsaPssSha384,
    saRsaPssSha512
  );

  TVerifyingKey = class(TRefObject)
  private
    FAlgorithm: TSignatureAlgorithm;
    FKey: TVerifierState;
    constructor Create(Algorithm: TSignatureAlgorithm; Key: TVerifierState);
  public
    class function FromSpki(Algorithm: TSignatureAlgorithm; const Der: TBytes): TVerifyingKey;
        static;
    class function FromPem(Algorithm: TSignatureAlgorithm; const Pem: string): TVerifyingKey;
        static;
    class function FromRaw(Algorithm: TSignatureAlgorithm; const Bytes: TBytes): TVerifyingKey;
        static;
    function Verify(const Message, Signature: TBytes): Boolean;
    function ExportSpki: TBytes;
    function ExportPem: string;
    property Algorithm: TSignatureAlgorithm read FAlgorithm;
  end;

  TSigningKey = class(TRefObject)
  private
    FAlgorithm: TSignatureAlgorithm;
    FKey: TSignerState;
    constructor Create(Algorithm: TSignatureAlgorithm; Key: TSignerState);
  public
    // A new key from the source of random numbers; RSA keys cannot be generated
    class function Generate(Algorithm: TSignatureAlgorithm): TSigningKey; static;
    class function FromPkcs8(Algorithm: TSignatureAlgorithm; const Der: TBytes): TSigningKey;
        static;
    class function FromPem(Algorithm: TSignatureAlgorithm; const Pem: string): TSigningKey;
        static;
    function Sign(const Message: TBytes): TBytes;
    function PublicKey: TVerifyingKey;
    function ExportPkcs8: TBytes;
    function ExportPem: string;
    property Algorithm: TSignatureAlgorithm read FAlgorithm;
  end;
