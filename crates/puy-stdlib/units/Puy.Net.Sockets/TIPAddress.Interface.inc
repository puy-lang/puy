type
  TAddressFamily = (IPv4, IPv6);

  TIPAddress = record
  private
    FFamily: TAddressFamily;
    FBytes: array[0..15] of Byte;
    function ByteCount: Integer;
    function Group(Index: Integer): Integer;
    function IPv4String(Offset: Integer): string;
    function GetHashCode: Int64;
  public
    class function Parse(const S: string): TIPAddress; static;
    class function TryParse(const S: string; out Address: TIPAddress): Boolean; static;
    class function FromBytes(const Bytes: TBytes): TIPAddress; static;
    class function Any: TIPAddress; static;
    class function IPv6Any: TIPAddress; static;
    class function Loopback: TIPAddress; static;
    class function IPv6Loopback: TIPAddress; static;
    function GetBytes: TBytes;
    function ToString: string;
    function IsLoopback: Boolean;
    function IsUnspecified: Boolean;
    property Family: TAddressFamily read FFamily;
    class operator Equal(const A, B: TIPAddress): Boolean;
    class operator NotEqual(const A, B: TIPAddress): Boolean;
  end;
