type
  TZCompressionStream = class(TStream)
  private
    type
      TFormat = (zfZlib, zfRaw, zfGzip);
  private
    FDest: TStream;
    FEncoder: TDeflateEncoder;
    FBuffer: TBytes;
    FUsed: Integer;
    FFormat: TFormat;
    FChecksum: Cardinal;
    FMemberSize: Cardinal;
    FClosed: Boolean;
    FFailed: Boolean;
    procedure Init(Level: TZCompressionLevel; Dest: TStream; WindowBits: Integer);
    procedure WriteHeader(Level: TZCompressionLevel; Bits: Byte);
    procedure WriteBlock(FinalBlock: Boolean);
    procedure WriteTrailer;
  protected
    function GetCanSeek: Boolean; override;
  public
    constructor Create(Level: TZCompressionLevel; Dest: TStream; WindowBits: Integer = 15);
        overload;
    constructor Create(Dest: TStream; Level: TZCompressionLevel; WindowBits: Integer = 15);
        overload;
    constructor Create(Dest: TStream); overload;
    destructor Destroy; override;
    function Read(var Buffer: TBytes; Offset, Count: Integer): Integer; overload; override;
    function Write(const Buffer: TBytes; Offset, Count: Integer): Integer; overload; override;
    function Seek(const Offset: Int64; Origin: TSeekOrigin): Int64; override;
    procedure Close; override;
  end;

  TZDecompressionStream = class(TStream)
  private
    FSource: TStream;
    FDecoder: TDeflateDecoder;
    FInput: TBytes;
    FOffset: Integer;
    FEnd: Integer;
    FFormat: TZCompressionStream.TFormat;
    FWindowBits: Byte;
    FChecksum: Cardinal;
    FMemberSize: Cardinal;
    FPosition: Int64;
    FDone: Boolean;
    FMemberComplete: Boolean;
    FClosed: Boolean;
    FFailure: string;
    function Refill: Boolean;
    function NextByte: Byte;
    function ReadWord32(LittleEndian: Boolean): Cardinal;
    procedure SkipBytes(Count: Integer);
    procedure SkipString;
    procedure StartMember;
    procedure FinishMember;
    procedure Fail(const MessageText: string);
    procedure CheckOpen;
  public
    constructor Create(Source: TStream; WindowBits: Integer = 15);
    function Read(var Buffer: TBytes; Offset, Count: Integer): Integer; overload; override;
    function Write(const Buffer: TBytes; Offset, Count: Integer): Integer; overload; override;
    function Seek(const Offset: Int64; Origin: TSeekOrigin): Int64; override;
    procedure Close; override;
  end;
