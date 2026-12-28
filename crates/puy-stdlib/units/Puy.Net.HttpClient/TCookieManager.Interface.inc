type
  /// One cookie. As `TCookie.Parse` reads it, and as `TCookieManager.SetCookies` takes it, `Domain`
  /// and `Path` are the attributes of the `Set-Cookie` header, empty when it had none. As a
  /// `TCookieManager` returns it, they are the host or domain and the path that it is sent to.
  TCookie = record
    Name: string;
    Value: string;
    Domain: string;
    Path: string;
    /// When it ends, if `Persistent`. A cookie that is not `Persistent` lasts as long as its
    /// manager.
    Expires: TInstant;
    Persistent: Boolean;
    /// Sent only to `https://` URLs.
    Secure: Boolean;
    /// Kept from the header; the client does not use it.
    HttpOnly: Boolean;
    /// Kept from the header; the client does not use it.
    SameSite: string;
    /// Sent only to the host `Domain`, not to those below it. `Parse` and `SetCookies` do not use
    /// it.
    HostOnly: Boolean;
    /// Reads the value of a `Set-Cookie` header. Attributes it does not know are left out. Raises
    /// `EArgumentException` when it has no name or no `=`, or is too long.
    class function Parse(const SetCookie: string): TCookie; static;
    /// `Parse` that returns `False` instead of raising.
    class function TryParse(const SetCookie: string; out Cookie: TCookie): Boolean; static;
  end;

  /// The cookies of a `THTTPClient`, or of several in one isolate that share it, by the rules of
  /// browsers (RFC 6265). They are in memory only: save `AllCookies` to keep them.
  TCookieManager = class(TRefObject)
  private
    FStore: TRefObject;
    procedure Store(const URI: TURI; const Cookie: TCookie);
    procedure StoreResponse(const URI: TURI; const SetCookies: TArray<string>);
    function Matching(const URI: TURI): TArray<TCookie>;
    function HeaderFor(const URI: TURI): string;
  public
    constructor Create;
    /// Keeps cookies as if a response from `URL` had set them. One that `URL` may not set is
    /// dropped without an error: of another domain, `Secure` from an `http://` URL, or from there
    /// one that would hide a `Secure` one of the same name. A cookie that has expired deletes the
    /// one of the same name, domain and path.
    procedure SetCookies(const URL: string; const Cookies: TArray<TCookie>);
    /// The cookies that a request to `URL` sends: those with the longest path first, and of those
    /// the oldest.
    function Cookies(const URL: string): TArray<TCookie>;
    /// All the cookies that have not expired, in the order they were kept.
    function AllCookies: TArray<TCookie>;
    /// Deletes a cookie. Returns `False` when there is none with that name, domain and path.
    function Delete(const Name, Domain, Path: string): Boolean;
    /// Deletes all the cookies.
    procedure Clear;
  end;
