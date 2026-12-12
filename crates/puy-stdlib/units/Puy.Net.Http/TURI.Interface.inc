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
