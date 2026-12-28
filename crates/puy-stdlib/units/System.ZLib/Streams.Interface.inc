type
  /// Compresses what is written to it into another stream, `Dest`, which it neither owns nor
  /// closes. Call `Close` before using the result: the last block and the checksum are written only
  /// then.
  ///
  /// `WindowBits` chooses the format, and within it the size of the window (15, 31 and -15
  /// are the largest, 32 KiB):
  ///
  /// - 8 to 15: zlib. 15 is the default.
  /// - 24 to 31: gzip.
  /// - -8 to -15: DEFLATE without a header or a checksum.
  ///
  /// Any other value raises `EArgumentException`.
  ///
  /// ```pascal
  /// uses System.Classes, System.SysUtils, System.ZLib;
  ///
  /// var Gzip := TMemoryStream.Create;
  /// var Writer := TZCompressionStream.Create(Gzip, TZCompressionLevel.zcDefault, 31);
  /// var Text := TEncoding.UTF8.GetBytes('hello');
  /// Writer.WriteBuffer(Text, Length(Text));
  /// Writer.Close;
  ///
  /// Gzip.Position := 0;
  /// var Plain := TMemoryStream.Create;
  /// Plain.CopyFrom(TZDecompressionStream.Create(Gzip, 31));
  /// WriteLn(TEncoding.UTF8.GetString(Plain.ToBytes)); // => hello
  /// ```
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
    /// Writes the zlib format with the level `zcDefault`.
    constructor Create(Dest: TStream); overload;
    destructor Destroy; override;
    /// Raises `EZCompressionError`: the stream can only be written.
    function Read(var Buffer: TBytes; Offset, Count: Integer): Integer; overload; override;
    function Write(const Buffer: TBytes; Offset, Count: Integer): Integer; overload; override;
    /// Raises `EStreamError`, also when only the position is asked for.
    function Seek(const Offset: Int64; Origin: TSeekOrigin): Int64; override;
    /// Writes what is left and the checksum. `Dest` stays open. Releasing the last reference does
    /// the same, but the end of a routine may come later than the use of the result.
    procedure Close; override;
  end;

  /// Expands the data of another stream, `Source`, while it is read. It neither owns nor closes
  /// `Source`. `WindowBits` chooses the format as for `TZCompressionStream`; the format is not
  /// detected. Damaged or cut data raises `EZDecompressionError` from the read that comes to it, so
  /// the data is whole only after a read has returned 0.
  ///
  /// With gzip, members that follow one another are all read, to the end of `Source`, as one run of
  /// data; anything else after a member is damaged data. The data of the other formats ends at its
  /// own end, and `Source` is then put right after it if it can seek.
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
  protected
    // False though Seek can skip forward: there is no size to ask for and no way back
    function GetCanSeek: Boolean; override;
  public
    constructor Create(Source: TStream; WindowBits: Integer = 15);
    function Read(var Buffer: TBytes; Offset, Count: Integer): Integer; overload; override;
    /// Raises `EZDecompressionError`: the stream can only be read.
    function Write(const Buffer: TBytes; Offset, Count: Integer): Integer; overload; override;
    /// Goes forward by expanding and dropping data, at most to the end. `Position` tells the place
    /// in the expanded data. Raises `EStreamError` for a move back or from the end. `CanSeek` is
    /// `False`, as the size is not known.
    function Seek(const Offset: Int64; Origin: TSeekOrigin): Int64; override;
    /// Ends the reading. `Source` stays open.
    procedure Close; override;
  end;
