type
  TUdpSocket = class(TRefObject, IPollable)
  private
    FHandle: TUdpHandle;
    FConnected: Boolean;
    FReadTimeout: Integer;
    FWriteTimeout: Integer;
    constructor Create(const Handle: TUdpHandle);
    procedure CheckOpen;
    procedure CheckConnected;
    function ReceiveDatagram(MaxSize: Integer; const Caller: string): TNativeDatagram;
    procedure SendDatagram(const Data: TBytes; const EndPoint: TIPEndPoint; ToPeer: Boolean);
    procedure ChangeGroup(
      const Group: TIPAddress;
      InterfaceIndex: Integer;
      Join: Boolean;
      const Caller: string
    );
    function GetLocalEndPoint: TIPEndPoint;
    function GetOption(Which: Integer): Integer;
    procedure SetOption(Which, Value: Integer);
    function GetBroadcast: Boolean;
    procedure SetBroadcast(Value: Boolean);
    function GetTtl: Integer;
    procedure SetTtl(Value: Integer);
    function GetMulticastTtl: Integer;
    procedure SetMulticastTtl(Value: Integer);
    function GetMulticastLoopback: Boolean;
    procedure SetMulticastLoopback(Value: Boolean);
    function GetReadTimeout: Integer;
    procedure SetReadTimeout(Value: Integer);
    function GetWriteTimeout: Integer;
    procedure SetWriteTimeout(Value: Integer);
  public
    class function Bind(const EndPoint: TIPEndPoint): TUdpSocket; overload; static;
    class function Bind(Port: Word; Family: TAddressFamily = TAddressFamily.IPv6): TUdpSocket;
        overload; static;
    procedure Connect(const EndPoint: TIPEndPoint);
    procedure SendTo(const Data: TBytes; const EndPoint: TIPEndPoint);
    function ReceiveFrom(out From: TIPEndPoint; MaxSize: Integer = 65536): TBytes;
    procedure Send(const Data: TBytes);
    function Receive(MaxSize: Integer = 65536): TBytes;
    procedure JoinMulticastGroup(const Group: TIPAddress; InterfaceIndex: Integer = 0);
    procedure LeaveMulticastGroup(const Group: TIPAddress; InterfaceIndex: Integer = 0);
    procedure Close;
    function PollSource: TPollSource;
    function PollPending(Events: TPollEvents): TPollEvents;
    function OSHandle: TOSHandle;
    function DetachOSHandle: TOSHandle;
    property LocalEndPoint: TIPEndPoint read GetLocalEndPoint;
    property Broadcast: Boolean read GetBroadcast write SetBroadcast;
    property Ttl: Integer read GetTtl write SetTtl;
    property MulticastTtl: Integer read GetMulticastTtl write SetMulticastTtl;
    property MulticastLoopback: Boolean read GetMulticastLoopback write SetMulticastLoopback;
    property ReadTimeout: Integer read GetReadTimeout write SetReadTimeout;
    property WriteTimeout: Integer read GetWriteTimeout write SetWriteTimeout;
  end;
