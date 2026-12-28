// The non-cryptographic hashes, for hash tables and checksums
// (docs/spec/stdlib/System.Hash/README.md 4).

type
  THashBobJenkins = record
  private
    FHash: Cardinal;
  public
    class function Create: THashBobJenkins; static;
    procedure Reset(AInitialValue: Integer = 0);
    procedure Update(const AData: TBytes); overload;
    procedure Update(const AData: TBytes; ALength: Integer); overload;
    procedure Update(const Input: string); overload;
    function HashAsBytes: TBytes;
    function HashAsInteger: Integer;
    function HashAsString: string;
    class function GetHashBytes(const AData: string): TBytes; static;
    class function GetHashString(const AString: string): string; static;
    class function GetHashValue(const AData: string): Integer; overload; static;
    class function GetHashValue(
      const AData: TBytes;
      ALength: Integer;
      AInitialValue: Integer = 0
    ): Integer; overload; static;
  end;

  THashFNV1a32 = record
  private
    // The hash xor the offset basis, so that the default value of the record starts from the
    // offset basis
    FDelta: Cardinal;
  public
    class function Create: THashFNV1a32; static;
    procedure Reset(AInitialValue: Cardinal = $811C9DC5);
    procedure Update(const AData: TBytes); overload;
    procedure Update(const AData: TBytes; ALength: Integer); overload;
    procedure Update(const Input: string); overload;
    function HashAsBytes: TBytes;
    function HashAsInteger: Integer;
    function HashAsString: string;
    class function GetHashBytes(const AData: string): TBytes; static;
    class function GetHashString(const AString: string): string; static;
    class function GetHashValue(const AData: string): Integer; overload; static;
    class function GetHashValue(const AData: TBytes; ALength: Integer): Integer; overload; static;
  end;

  // CRC-32 as zip, gzip and PNG use it. It detects accidental damage, not tampering.
  THashCRC32 = record
  private
    FHash: Cardinal;
  public
    class function Create: THashCRC32; static;
    procedure Reset(AInitialValue: Cardinal = 0);
    procedure Update(const AData: TBytes); overload;
    procedure Update(const AData: TBytes; ALength: Integer); overload;
    procedure Update(const AData: TBytes; AOffset, ALength: Integer); overload;
    procedure Update(const Input: string); overload;
    function HashAsBytes: TBytes;
    function HashAsCardinal: Cardinal;
    function HashAsInteger: Integer;
    function HashAsString: string;
    class function GetHashBytes(const AData: string): TBytes; static;
    class function GetHashString(const AString: string): string; static;
    class function GetHashValue(const AData: string): Cardinal; overload; static;
    class function GetHashValue(const AData: TBytes): Cardinal; overload; static;
    class function GetHashValue(const AData: TBytes; ALength: Integer): Cardinal; overload; static;
    class function GetHashValue(const AData: TBytes; AOffset, ALength: Integer): Cardinal; overload;
        static;
  end;
