type
  // One cookie. As read from a Set-Cookie value (TCookie.Parse) or given to
  // TCookieManager.SetCookies, Domain and Path are the attributes ('' when absent: the cookie goes
  // to the request's host only, under the default path). As the manager returns it, Domain is the
  // host or domain it goes to (HostOnly when only to that host) and Path the path it goes under.
  // Expires counts only when Persistent; a cookie without it lasts as long as its manager.
  TCookie = record
    Name: string;
    Value: string;
    Domain: string;
    Path: string;
    Expires: TInstant;
    Persistent: Boolean;
    Secure: Boolean;
    HttpOnly: Boolean;
    SameSite: string;
    HostOnly: Boolean;
    class function Parse(const SetCookie: string): TCookie; static;
    class function TryParse(const SetCookie: string; out Cookie: TCookie): Boolean; static;
  end;

  // The cookies of a THTTPClient (or of several that share it), kept in memory by the storage
  // rules of RFC 6265: SetCookies keeps the cookies a response from a URL set, Cookies returns
  // those a request to a URL sends.
  TCookieManager = class(TRefObject)
  private
    FStore: TRefObject;
    procedure Store(const URI: TURI; const Cookie: TCookie);
    procedure StoreResponse(const URI: TURI; const SetCookies: TArray<string>);
    function Matching(const URI: TURI): TArray<TCookie>;
    function HeaderFor(const URI: TURI): string;
  public
    constructor Create;
    procedure SetCookies(const URL: string; const Cookies: TArray<TCookie>);
    function Cookies(const URL: string): TArray<TCookie>;
    function AllCookies: TArray<TCookie>;
    function Delete(const Name, Domain, Path: string): Boolean;
    procedure Clear;
  end;
