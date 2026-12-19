// Issuing and checking tickets (docs/spec/stdlib/Puy.Net.AuthTickets/README.md 2, 4 to 6).

type
  // The nonces of the tickets already used, kept until the tickets expire. The standard table
  // is in the memory of the process; a server of several processes shares one of its own.
  IAuthTicketReplayStore = interface
    // True if Nonce was not used before, which marks it used until ExpiresAt (UNIX time in
    // milliseconds: the expiry of the ticket plus ClockSkew, after which it can no longer pass)
    function TryUse(const Nonce: string; ExpiresAt: Int64): Boolean;
  end;

  TAuthTicketOptions = record
    // How long an issued ticket lasts, in milliseconds (1000 to 300000; default 30000)
    Lifetime: Integer;
    // The difference allowed between the clocks of the issuer and the checker, in
    // milliseconds (0 to 300000; default 5000)
    ClockSkew: Integer;
    // Whether VerifyRequest reads the ticket of the query (default True)
    AllowQueryTicket: Boolean;
    // The size of the standard table of nonces (at least 1; default 100000)
    MaxReplayEntries: Integer;
    class function Default: TAuthTicketOptions; static;
  end;

  TAuthTickets = class(TRefObject)
  private
    FSigners: TArray<IAuthTicketSigner>;
    FOptions: TAuthTicketOptions;
    FStore: IAuthTicketReplayStore;
    procedure Init(
      const Signers: array of IAuthTicketSigner;
      const Options: TAuthTicketOptions;
      const Store: IAuthTicketReplayStore
    );
    procedure Refuse(const Reason, Audience: string);
  public
    // hs256 with the key named 'default'
    constructor Create(const Key: TBytes); overload;
    // Issues with the first signer, checks with all of them
    constructor Create(const Signers: array of IAuthTicketSigner); overload;
    constructor Create(
      const Signers: array of IAuthTicketSigner;
      const Options: TAuthTicketOptions;
      const Store: IAuthTicketReplayStore = nil
    ); overload;
    function Issue(const Identity, Audience: string): string;
    function Verify(const Ticket, Audience: string; var Identity: string): Boolean;
    function VerifyRequest(
      const Request: THttpServerRequest;
      const Audience: string;
      var Identity: string
    ): Boolean;
    // For TWebSocketAcceptOptions.Authorize: VerifyRequest with Audience
    function Authorizer(const Audience: string): THttpRequestAuthorizer;
    // The token a request carries: the subprotocol puy.ticket.<token>, else (when AllowQuery)
    // the query's ticket; False if there is none, or two or more where it is read
    class function ReadToken(
      const Request: THttpServerRequest;
      AllowQuery: Boolean;
      var Token: string
    ): Boolean; static;
  end;
