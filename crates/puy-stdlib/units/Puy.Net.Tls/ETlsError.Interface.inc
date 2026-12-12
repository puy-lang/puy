type
  TTlsErrorReason = (
    HandshakeFailed,
    CertificateExpired,
    CertificateNotYetValid,
    UnknownIssuer,
    NameMismatch,
    Blocked,
    Excluded,
    Revoked,
    BadCertificate,
    ProtocolError,
    Truncated,
    EmptyStore,
    Other
  );

  ETlsError = class(ESocketError)
  private
    FReason: TTlsErrorReason;
    FBlockedCertificate: string;
  public
    property Reason: TTlsErrorReason read FReason;
    property BlockedCertificate: string read FBlockedCertificate;
  end;
