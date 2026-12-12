type
  TTlsVersion = (Tls12, Tls13);

  TTlsClientOptions = record
    ServerName: string;
    Trust: TTlsTrust;
    ClientCertificatePem: string;
    ClientPrivateKeyPem: string;
    Alpn: TArray<string>;
    MinVersion: TTlsVersion;
    DangerousAcceptAnyCertificate: Boolean;
  end;

  TTlsClientAuth = (None, Optional, Required);

  TTlsServerOptions = record
    CertificatePem: string;
    PrivateKeyPem: string;
    Alpn: TArray<string>;
    MinVersion: TTlsVersion;
    ClientAuth: TTlsClientAuth;
    ClientTrust: TTlsTrust;
  end;

  TTlsStream = class(TIOStream)
  private
    FInner: TStream;
    FOwnsInner: Boolean;
    FPeerName: string;
    FSession: TTlsSession;
    FHandshakeComplete: Boolean;
    FBusy: Boolean;
    procedure BeginOperation;
    procedure CheckHandshakeComplete;
    procedure HandshakeCore;
    procedure FlushCiphertext;
    procedure ReceiveCiphertext;
    procedure RaiseTlsError(Reason: TTlsErrorReason; const Fingerprint, Detail: string);
    function GetProtocolVersion: TTlsVersion;
    function GetCipherSuite: string;
    function GetNegotiatedAlpn: string;
    function GetPeerCertificates: TArray<TBytes>;
  protected
    function ReadCore(var Buffer: TBytes; Offset, Count: Integer): Integer; override;
    function WriteCore(const Buffer: TBytes; Offset, Count: Integer): Integer; override;
    procedure CloseCore; override;
    function PollSourceCore: TPollSource; override;
  public
    constructor Create(
      const Inner: TStream;
      const Options: TTlsClientOptions;
      OwnsInner: Boolean = True
    );
    constructor CreateServer(
      const Inner: TStream;
      const Options: TTlsServerOptions;
      OwnsInner: Boolean = True
    );
    procedure Handshake;
    function PollPending(Events: TPollEvents): TPollEvents; override;
    class function Connect(const Host: string; Port: Word; Timeout: Integer = -1): TTlsStream;
        overload; static;
    class function Connect(
      const Host: string;
      Port: Word;
      const Options: TTlsClientOptions;
      Timeout: Integer = -1
    ): TTlsStream; overload; static;
    property ProtocolVersion: TTlsVersion read GetProtocolVersion;
    property CipherSuite: string read GetCipherSuite;
    property NegotiatedAlpn: string read GetNegotiatedAlpn;
    property PeerCertificates: TArray<TBytes> read GetPeerCertificates;
  end;
