type
  TURI = record
  private
    FHasAuthority: Boolean;
    FHasQuery: Boolean;
  public
    Scheme: string;
    UserName: string;
    Password: string;
    Host: string;
    Port: Integer;
    Path: string;
    Query: string;
    Fragment: string;
    constructor Create(const S: string);
    function ToString: string;
    function Resolve(const Reference: string): TURI;
    class function ComposeURI(
      const Scheme, UserName, Password, Host: string;
      Port: Integer;
      const Path, Query, Fragment: string
    ): string; static;
    class function URLEncode(const S: string; SpaceAsPlus: Boolean = False): string; static;
    class function URLDecode(const S: string; PlusAsSpace: Boolean = False): string; static;
  end;

// The host as a URL writes it: an IPv6 address in brackets.
function HttpHostText(const Host: string): string;

// The value of Authorization or Proxy-Authorization (Basic, RFC 7617) for the user name and
// password of URI, percent-decoded and in UTF-8.
function HttpBasicCredentials(const URI: TURI): string;
