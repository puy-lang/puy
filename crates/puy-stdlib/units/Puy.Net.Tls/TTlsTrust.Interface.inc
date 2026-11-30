type
  TTlsTrust = class(TRefObject)
  private
    FData: TTlsTrustData;
    constructor CreateWith(const Data: TTlsTrustData);
  public
    constructor Create;
    procedure AddCertificates(const Pem: string);
    procedure AddCertificatesFromFile(const Path: string);
    procedure ExcludeCertificate(const Sha256: string);
    procedure ExcludePublicKey(const Sha256: string);
    procedure ReplaceWith(const Pem: string);
    procedure ReplaceWithBundled;
    class procedure SetDefault(const Trust: TTlsTrust); static;
    class function Default: TTlsTrust; static;
  end;
