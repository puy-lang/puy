type
  TIPEndPoint = record
  private
    function GetHashCode: Int64;
  public
    Address: TIPAddress;
    Port: Word;
    constructor Create(const Address: TIPAddress; Port: Word);
    class function Parse(const S: string): TIPEndPoint; static;
    class function TryParse(const S: string; out EndPoint: TIPEndPoint): Boolean; static;
    function ToString: string;
    class operator Equal(const A, B: TIPEndPoint): Boolean;
    class operator NotEqual(const A, B: TIPEndPoint): Boolean;
  end;
