// The cryptographic hashes MD5, SHA-1 and SHA-2, computed by System.Hash.Native
// (docs/spec/stdlib/System.Hash/README.md 2).

type
  THashMD5 = record
  private
    FState: TDigestState;
    FFinished: Boolean;
    function Algorithm: Byte;
  public
    class function Create: THashMD5; static;
    procedure Reset;
    procedure Update(const AData: TBytes); overload;
    procedure Update(const AData: TBytes; ALength: Integer); overload;
    procedure Update(const Input: string); overload;
    function GetBlockSize: Integer;
    function GetHashSize: Integer;
    function HashAsBytes: TBytes;
    function HashAsString: string;
    class function GetHashBytes(const AData: string): TBytes; overload; static;
    class function GetHashBytes(const AStream: TStream): TBytes; overload; static;
    class function GetHashString(const AString: string): string; overload; static;
    class function GetHashString(const AStream: TStream): string; overload; static;
    class function GetHashBytesFromFile(const AFileName: string): TBytes; static;
    class function GetHashStringFromFile(const AFileName: string): string; static;
    class function GetHMAC(const AData, AKey: string): string; static;
    class function GetHMACAsBytes(const AData, AKey: string): TBytes; overload; static;
    class function GetHMACAsBytes(const AData, AKey: TBytes): TBytes; overload; static;
  end;

  THashSHA1 = record
  private
    FState: TDigestState;
    FFinished: Boolean;
    function Algorithm: Byte;
  public
    class function Create: THashSHA1; static;
    procedure Reset;
    procedure Update(const AData: TBytes); overload;
    procedure Update(const AData: TBytes; ALength: Integer); overload;
    procedure Update(const Input: string); overload;
    function GetBlockSize: Integer;
    function GetHashSize: Integer;
    function HashAsBytes: TBytes;
    function HashAsString: string;
    class function GetHashBytes(const AData: string): TBytes; overload; static;
    class function GetHashBytes(const AStream: TStream): TBytes; overload; static;
    class function GetHashString(const AString: string): string; overload; static;
    class function GetHashString(const AStream: TStream): string; overload; static;
    class function GetHashBytesFromFile(const AFileName: string): TBytes; static;
    class function GetHashStringFromFile(const AFileName: string): string; static;
    class function GetHMAC(const AData, AKey: string): string; static;
    class function GetHMACAsBytes(const AData, AKey: string): TBytes; overload; static;
    class function GetHMACAsBytes(const AData, AKey: TBytes): TBytes; overload; static;
  end;

  THashSHA2 = record
  private
    FState: TDigestState;
    FFinished: Boolean;
    FVersion: TSHA2Version;
    function Algorithm: Byte;
  public
    class function Create(AHashVersion: TSHA2Version = TSHA2Version.SHA256): THashSHA2; static;
    procedure Reset;
    procedure Update(const AData: TBytes); overload;
    procedure Update(const AData: TBytes; ALength: Integer); overload;
    procedure Update(const Input: string); overload;
    function GetBlockSize: Integer;
    function GetHashSize: Integer;
    function HashAsBytes: TBytes;
    function HashAsString: string;
    class function GetHashBytes(
      const AData: string;
      AHashVersion: TSHA2Version = TSHA2Version.SHA256
    ): TBytes; overload; static;
    class function GetHashBytes(
      const AStream: TStream;
      AHashVersion: TSHA2Version = TSHA2Version.SHA256
    ): TBytes; overload; static;
    class function GetHashString(
      const AString: string;
      AHashVersion: TSHA2Version = TSHA2Version.SHA256
    ): string; overload; static;
    class function GetHashString(
      const AStream: TStream;
      AHashVersion: TSHA2Version = TSHA2Version.SHA256
    ): string; overload; static;
    class function GetHashBytesFromFile(
      const AFileName: string;
      AHashVersion: TSHA2Version = TSHA2Version.SHA256
    ): TBytes; static;
    class function GetHashStringFromFile(
      const AFileName: string;
      AHashVersion: TSHA2Version = TSHA2Version.SHA256
    ): string; static;
    class function GetHMAC(
      const AData, AKey: string;
      AHashVersion: TSHA2Version = TSHA2Version.SHA256
    ): string; static;
    class function GetHMACAsBytes(
      const AData, AKey: string;
      AHashVersion: TSHA2Version = TSHA2Version.SHA256
    ): TBytes; overload; static;
    class function GetHMACAsBytes(
      const AData, AKey: TBytes;
      AHashVersion: TSHA2Version = TSHA2Version.SHA256
    ): TBytes; overload; static;
  end;
