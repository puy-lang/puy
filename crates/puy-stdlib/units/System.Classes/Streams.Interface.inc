type
  /// Where `TStream.Seek` counts from.
  TSeekOrigin = (soBeginning, soCurrent, soEnd);

  /// A stream that fails: one that is closed, a position before the start, a stream that cannot
  /// seek or change its size.
  EStreamError = class(Exception)
  private
    FErrorKind: TIOErrorKind;
    FErrorCode: Integer;
  public
    /// The kind of the failure of the host, as in `EInOutError`; `ekNone` when the host did not
    /// fail (Puy only).
    property ErrorKind: TIOErrorKind read FErrorKind write FErrorKind;
    /// The error code of the OS; 0 when the host did not fail (Puy only).
    property ErrorCode: Integer read FErrorCode write FErrorCode;
  end;

  /// `TFileStream` could not create the file. `ErrorKind` has the reason.
  EFCreateError = class(EStreamError);
  /// `TFileStream` could not open the file. `ErrorKind` has the reason: `ekNotFound` for a missing
  /// one.
  EFOpenError = class(EStreamError);
  EFilerError = class(EStreamError);
  /// A read that failed, or that ended before all the bytes asked for (`ReadBuffer`, `CopyFrom`).
  EReadError = class(EFilerError);
  /// A write that failed or was cut short.
  EWriteError = class(EFilerError);

  /// A sequence of bytes with a position, the base of the streams. A stream is reference counted:
  /// it closes when its last reference goes, or at once with `Close`.
  ///
  /// `Read` may return fewer bytes than asked for before the end; `ReadBuffer` reads them all or
  /// raises. A descendant overrides `Read`, `Write` and `Seek`, and the other methods work on top
  /// of them; one whose `Seek` or `Size` does not work also overrides `GetCanSeek`.
  ///
  /// ```pascal
  /// uses System.Classes;
  ///
  /// var Stream := TMemoryStream.Create;
  /// Stream.WriteText('hello');
  /// Stream.Position := 1;
  /// var Buffer: TArray<Byte>;
  /// SetLength(Buffer, 3);
  /// Stream.ReadBuffer(Buffer, 3);
  /// WriteLn(Chr(Buffer[0]), ' ', Stream.Position, ' ', Stream.Size); // => e 4 5
  /// ```
  TStream = class(TRefObject)
  private
    // The bytes of a value of ReadData / WriteData
    FScratch: TBytes;
    function GetPosition: Int64;
    procedure SetPosition(const Pos: Int64);
    function ReadBits(var Bits: UInt64; Size, Count: Integer): Integer;
    function WriteBits(Bits: UInt64; Size, Count: Integer): Integer;
  protected
    /// The value of `Size`. As it is here, seeks to the end and back.
    function GetSize: Int64; virtual;
    /// Sets `Size`. As it is here, raises `EStreamError`: a stream that can change its size
    /// overrides it.
    procedure SetSize(const NewSize: Int64); virtual;
    /// The value of `CanSeek`, `True` as it is here (Puy only). Override it to return `False` when
    /// `Seek` or `Size` does not work: `CopyFrom` and others ask it before they choose how to read.
    function GetCanSeek: Boolean; virtual;
    /// Raises `ERangeError` unless `Count` bytes from `Buffer[Offset]` on are in `Buffer`: the
    /// check that `Read` and `Write` of the standard streams make, for a descendant to make the
    /// same (Puy only).
    class procedure CheckBufferRange(const Buffer: TBytes; Offset, Count: Integer); static;
  public
    /// Reads at most `Count` bytes into `Buffer` from `Buffer[Offset]` on, and returns how many: 0
    /// only at the end, or when `Count` is 0. `Buffer` is not made longer: raises `ERangeError`
    /// when it does not have room for `Count` bytes. A stream such as a socket or a pipe waits
    /// until something has come, then returns what is there.
    function Read(var Buffer: TBytes; Offset, Count: Integer): Integer; overload; virtual;
        abstract;
    /// `Read` into the start of `Buffer`.
    function Read(var Buffer: TBytes; Count: Integer): Integer; overload;
    /// Writes `Count` bytes from `Buffer[Offset]` on, and returns how many were written. Raises
    /// `ERangeError` when they are not all in `Buffer`.
    function Write(const Buffer: TBytes; Offset, Count: Integer): Integer; overload; virtual;
        abstract;
    /// `Write` from the start of `Buffer`.
    function Write(const Buffer: TBytes; Count: Integer): Integer; overload;
    /// Moves the position and returns the new one. Raises `EStreamError` for a position before the
    /// start, and in a stream that cannot seek.
    function Seek(const Offset: Int64; Origin: TSeekOrigin): Int64; virtual; abstract;
    /// Reads exactly `Count` bytes into the start of `Buffer`, waiting for them if need be. Raises
    /// `EReadError` when the stream ends first.
    procedure ReadBuffer(var Buffer: TBytes; Count: Integer); overload;
    /// Reads exactly `Count` bytes into `Buffer` from `Buffer[Offset]` on.
    procedure ReadBuffer(var Buffer: TBytes; Offset, Count: Integer); overload;
    /// Writes `Count` bytes from the start of `Buffer`. Raises `EWriteError` unless all are
    /// written.
    procedure WriteBuffer(const Buffer: TBytes; Count: Integer); overload;
    /// Writes `Count` bytes from `Buffer[Offset]` on. Raises `EWriteError` unless all are written.
    procedure WriteBuffer(const Buffer: TBytes; Offset, Count: Integer); overload;
    /// Copies `Count` bytes from the position of `Source` to that of this stream, and returns the
    /// number. Raises `EReadError` when `Source` ends first.
    ///
    /// With `Count` 0, copies all of `Source` **from its start**, wherever its position is; when
    /// `Source` cannot seek (`CanSeek`), what is left of it.
    function CopyFrom(const Source: TStream; Count: Int64 = 0): Int64;
    /// Closes the stream at once instead of with its last reference (Puy only). A file is closed, a
    /// stream in memory lets its bytes go, and any later use raises `EStreamError`. Closing again
    /// does nothing. As it is here, does nothing: a descendant that holds something overrides it.
    procedure Close; virtual;
    /// Writes the text in UTF-8, without a byte order mark (Puy only).
    procedure WriteText(const S: string); overload;
    /// Writes the text in `AEncoding`, without a byte order mark (Puy only). `nil` is UTF-8.
    procedure WriteText(const S: string; AEncoding: TEncoding); overload;
    /// Reads the bytes of a value, little-endian on every target, and returns how many were read.
    /// At the end of the stream these may be fewer than the value has: then only its low bytes
    /// change. `ReadBufferData` raises instead.
    function ReadData(var Buffer: Boolean): Integer; overload;
    /// Reads `Count` bytes: the first are the value, and any after those of the value are skipped.
    function ReadData(var Buffer: Boolean; Count: Integer): Integer; overload;
    function ReadData(var Buffer: Char): Integer; overload;
    function ReadData(var Buffer: Char; Count: Integer): Integer; overload;
    function ReadData(var Buffer: ShortInt): Integer; overload;
    function ReadData(var Buffer: ShortInt; Count: Integer): Integer; overload;
    function ReadData(var Buffer: Byte): Integer; overload;
    function ReadData(var Buffer: Byte; Count: Integer): Integer; overload;
    function ReadData(var Buffer: SmallInt): Integer; overload;
    function ReadData(var Buffer: SmallInt; Count: Integer): Integer; overload;
    function ReadData(var Buffer: Word): Integer; overload;
    function ReadData(var Buffer: Word; Count: Integer): Integer; overload;
    function ReadData(var Buffer: Integer): Integer; overload;
    function ReadData(var Buffer: Integer; Count: Integer): Integer; overload;
    function ReadData(var Buffer: Cardinal): Integer; overload;
    function ReadData(var Buffer: Cardinal; Count: Integer): Integer; overload;
    function ReadData(var Buffer: Int64): Integer; overload;
    function ReadData(var Buffer: Int64; Count: Integer): Integer; overload;
    function ReadData(var Buffer: UInt64): Integer; overload;
    function ReadData(var Buffer: UInt64; Count: Integer): Integer; overload;
    function ReadData(var Buffer: Single): Integer; overload;
    function ReadData(var Buffer: Single; Count: Integer): Integer; overload;
    function ReadData(var Buffer: Double): Integer; overload;
    function ReadData(var Buffer: Double; Count: Integer): Integer; overload;
    /// Writes the bytes of a value, little-endian on every target, and returns how many were
    /// written.
    function WriteData(const Buffer: Boolean): Integer; overload;
    /// Writes `Count` bytes: those of the value, then zeros; only its low bytes when `Count` is
    /// smaller.
    function WriteData(const Buffer: Boolean; Count: Integer): Integer; overload;
    function WriteData(const Buffer: Char): Integer; overload;
    function WriteData(const Buffer: Char; Count: Integer): Integer; overload;
    function WriteData(const Buffer: ShortInt): Integer; overload;
    function WriteData(const Buffer: ShortInt; Count: Integer): Integer; overload;
    function WriteData(const Buffer: Byte): Integer; overload;
    function WriteData(const Buffer: Byte; Count: Integer): Integer; overload;
    function WriteData(const Buffer: SmallInt): Integer; overload;
    function WriteData(const Buffer: SmallInt; Count: Integer): Integer; overload;
    function WriteData(const Buffer: Word): Integer; overload;
    function WriteData(const Buffer: Word; Count: Integer): Integer; overload;
    function WriteData(const Buffer: Integer): Integer; overload;
    function WriteData(const Buffer: Integer; Count: Integer): Integer; overload;
    function WriteData(const Buffer: Cardinal): Integer; overload;
    function WriteData(const Buffer: Cardinal; Count: Integer): Integer; overload;
    function WriteData(const Buffer: Int64): Integer; overload;
    function WriteData(const Buffer: Int64; Count: Integer): Integer; overload;
    function WriteData(const Buffer: UInt64): Integer; overload;
    function WriteData(const Buffer: UInt64; Count: Integer): Integer; overload;
    function WriteData(const Buffer: Single): Integer; overload;
    function WriteData(const Buffer: Single; Count: Integer): Integer; overload;
    function WriteData(const Buffer: Double): Integer; overload;
    function WriteData(const Buffer: Double; Count: Integer): Integer; overload;
    /// `ReadData` that raises `EReadError` when the stream ends first.
    procedure ReadBufferData(var Buffer: Boolean); overload;
    procedure ReadBufferData(var Buffer: Boolean; Count: Integer); overload;
    procedure ReadBufferData(var Buffer: Char); overload;
    procedure ReadBufferData(var Buffer: Char; Count: Integer); overload;
    procedure ReadBufferData(var Buffer: ShortInt); overload;
    procedure ReadBufferData(var Buffer: ShortInt; Count: Integer); overload;
    procedure ReadBufferData(var Buffer: Byte); overload;
    procedure ReadBufferData(var Buffer: Byte; Count: Integer); overload;
    procedure ReadBufferData(var Buffer: SmallInt); overload;
    procedure ReadBufferData(var Buffer: SmallInt; Count: Integer); overload;
    procedure ReadBufferData(var Buffer: Word); overload;
    procedure ReadBufferData(var Buffer: Word; Count: Integer); overload;
    procedure ReadBufferData(var Buffer: Integer); overload;
    procedure ReadBufferData(var Buffer: Integer; Count: Integer); overload;
    procedure ReadBufferData(var Buffer: Cardinal); overload;
    procedure ReadBufferData(var Buffer: Cardinal; Count: Integer); overload;
    procedure ReadBufferData(var Buffer: Int64); overload;
    procedure ReadBufferData(var Buffer: Int64; Count: Integer); overload;
    procedure ReadBufferData(var Buffer: UInt64); overload;
    procedure ReadBufferData(var Buffer: UInt64; Count: Integer); overload;
    procedure ReadBufferData(var Buffer: Single); overload;
    procedure ReadBufferData(var Buffer: Single; Count: Integer); overload;
    procedure ReadBufferData(var Buffer: Double); overload;
    procedure ReadBufferData(var Buffer: Double; Count: Integer); overload;
    /// `WriteData` that raises `EWriteError` unless all the bytes are written.
    procedure WriteBufferData(const Buffer: Boolean); overload;
    procedure WriteBufferData(const Buffer: Boolean; Count: Integer); overload;
    procedure WriteBufferData(const Buffer: Char); overload;
    procedure WriteBufferData(const Buffer: Char; Count: Integer); overload;
    procedure WriteBufferData(const Buffer: ShortInt); overload;
    procedure WriteBufferData(const Buffer: ShortInt; Count: Integer); overload;
    procedure WriteBufferData(const Buffer: Byte); overload;
    procedure WriteBufferData(const Buffer: Byte; Count: Integer); overload;
    procedure WriteBufferData(const Buffer: SmallInt); overload;
    procedure WriteBufferData(const Buffer: SmallInt; Count: Integer); overload;
    procedure WriteBufferData(const Buffer: Word); overload;
    procedure WriteBufferData(const Buffer: Word; Count: Integer); overload;
    procedure WriteBufferData(const Buffer: Integer); overload;
    procedure WriteBufferData(const Buffer: Integer; Count: Integer); overload;
    procedure WriteBufferData(const Buffer: Cardinal); overload;
    procedure WriteBufferData(const Buffer: Cardinal; Count: Integer); overload;
    procedure WriteBufferData(const Buffer: Int64); overload;
    procedure WriteBufferData(const Buffer: Int64; Count: Integer); overload;
    procedure WriteBufferData(const Buffer: UInt64); overload;
    procedure WriteBufferData(const Buffer: UInt64; Count: Integer); overload;
    procedure WriteBufferData(const Buffer: Single); overload;
    procedure WriteBufferData(const Buffer: Single; Count: Integer); overload;
    procedure WriteBufferData(const Buffer: Double); overload;
    procedure WriteBufferData(const Buffer: Double; Count: Integer); overload;
    /// The position in bytes, from 0. Raises `EStreamError` in a stream that has none.
    property Position: Int64 read GetPosition write SetPosition;
    /// The size in bytes. Setting it cuts the stream, or extends it with zeros. Raises
    /// `EStreamError` in a stream that does not know its size, or cannot change it.
    property Size: Int64 read GetSize write SetSize;
    /// Whether the stream can move to any position and knows its `Size` (Puy only). `False` for the
    /// standard input, pipes, sockets and the streams that expand data; some of those still skip
    /// forward with `Seek`.
    property CanSeek: Boolean read GetCanSeek;
  end;

  /// A stream on an open file. Programs use `TFileStream`: the handle is one of Puy, not of the OS.
  /// Raises `EReadError`, `EWriteError` or `EStreamError` when the host fails, with the reason in
  /// `ErrorKind`.
  THandleStream = class(TStream)
  private
    // The host's file (nil for a file of an installed file system, and once closed)
    FHandle: TFileHandle;
    // The file every operation goes through: FHandle's, or the installed file system's
    FFile: IFileHandle;
    FFileName: string;
    procedure CheckOpen;
  protected
    function GetSize: Int64; override;
    procedure SetSize(const NewSize: Int64); override;
  public
    constructor Create(const AHandle: TFileHandle);
    destructor Destroy; override;
    function Read(var Buffer: TBytes; Offset, Count: Integer): Integer; overload; override;
    function Write(const Buffer: TBytes; Offset, Count: Integer): Integer; overload; override;
    function Seek(const Offset: Int64; Origin: TSeekOrigin): Int64; override;
    /// Writes what is buffered and closes the file, also when that fails, which raises
    /// `EWriteError`.
    procedure Close; override;
    /// `nil` once the stream is closed, and for a file that is not one of the host by its path: of
    /// an installed file system (`TFileSystem`) or of a `TDirectoryScope`.
    property Handle: TFileHandle read FHandle;
  end;

  /// A stream on a file opened by name. Raises `EFCreateError` or `EFOpenError` when it cannot be
  /// created or opened, and `ENotSupportedException` when the target has no files.
  ///
  /// `Mode` is one of these:
  ///
  /// - `fmCreate`: creates the file, or empties an existing one, to read and write. With
  ///   `or fmExclusive`, only if nothing is there yet: of several programs that try, one succeeds,
  ///   and the others get `EFCreateError` with `ekAlreadyExists`.
  /// - `fmOpenRead`, `fmOpenWrite`, `fmOpenReadWrite`: opens an existing file, at its start.
  ///
  /// The `fmShare` modes can be added with `or`, but do nothing: see `TFileLock` of `Puy.Paths`.
  /// `TFile.Open` of `System.IOUtils` has more ways to open one.
  ///
  /// ```pascal no-run
  /// uses System.Classes, System.SysUtils;
  ///
  /// var Log := TFileStream.Create('app.log', fmOpenReadWrite);
  /// Log.Seek(0, TSeekOrigin.soEnd);
  /// Log.WriteText('done'#10);
  /// Log.Close;
  /// ```
  TFileStream = class(THandleStream)
  private
    constructor CreateAs(const AFileName: string; How: TFileOpenMode);
    constructor CreateNew(const AFileName: string; const Permissions: TFilePermissions);
    constructor CreateFrom(const AFile: IFileHandle; const AFileName: string);
  protected
    // Internal to the standard library: the existing file opened as Way (fmOpenRead, ...) asks,
    // or a missing one created to read and write. A file that another program creates in the
    // meantime keeps its contents.
    class function OpenOrCreate(const AFileName: string; Way: Word): TFileStream; static;
    // Internal to the standard library: a file that must not exist yet, created with exactly
    // Permissions. An installed file system must have IFileSystemPermissions.
    class function CreateWithPermissions(
      const AFileName: string;
      const Permissions: TFilePermissions
    ): TFileStream; static;
    // Internal to the standard library: a stream on AFile, which is open and the stream's now.
    // AFileName is its FileName. Handle is nil.
    class function CreateOver(
      const AFile: IFileHandle;
      const AFileName: string
    ): TFileStream; static;
  public
    constructor Create(const AFileName: string; Mode: Word); overload;
    /// `Rights` has no effect. To choose the permissions of a new file, use `TFile.CreateNew`.
    constructor Create(const AFileName: string; Mode: Word; Rights: Cardinal); overload;
    /// Writes all of `Buffer` at the position and leaves the variable `nil`, so that nothing can
    /// change the array through it while the write waits (Puy only).
    ///
    /// Returns `True` if no other variable referred to the array: then the write never makes a copy
    /// of a large one. With `False` the bytes are written all the same, but changing the array
    /// through another variable meanwhile copies it. Raises `EAliasError` while an element of it is
    /// lent to a `var` parameter, except with an installed file system, which gets the array as it
    /// is.
    ///
    /// If the write fails, `Buffer` has its array back and the exception goes on. Only a write left
    /// behind by `TTimeoutOption.AbandonBlocking` leaves it `nil`, as it may still read the array.
    function WriteMoved(var Buffer: TBytes): Boolean;
    /// The name as it was given.
    property FileName: string read FFileName;
  end;

  /// A stream in memory. It can hold more than 2 GB, and does not copy its bytes to grow; `ToBytes`
  /// gives a copy of them. The position may be past the end: a write there fills the gap with
  /// zeros.
  TMemoryStream = class(TStream)
  private
    // The blocks and where each starts in the stream
    FChunks: TArray<TBytes>;
    FStarts: TArray<Int64>;
    FCapacity: Int64;
    FSize: Int64;
    FPosition: Int64;
    FClosed: Boolean;
    // One block that grows by copying, at most MaxInt bytes (TBytesStream)
    FSingle: Boolean;
    procedure CheckOpen;
    procedure Reserve(const NewCapacity: Int64);
    function ChunkAt(const Pos: Int64): Integer;
    procedure CopyOut(const Pos: Int64; var Buffer: TBytes; Offset, Count: Integer);
    procedure CopyIn(const Pos: Int64; const Buffer: TBytes; Offset, Count: Integer);
    procedure CopyTo(const Stream: TStream; const From, Count: Int64);
  protected
    function GetSize: Int64; override;
    procedure SetSize(const NewSize: Int64); override;
  public
    function Read(var Buffer: TBytes; Offset, Count: Integer): Integer; overload; override;
    function Write(const Buffer: TBytes; Offset, Count: Integer): Integer; overload; override;
    function Seek(const Offset: Int64; Origin: TSeekOrigin): Int64; override;
    /// Lets the bytes go. Any later use raises `EStreamError`: take what you need first.
    procedure Close; override;
    /// Empties the stream, with `Size` and `Position` 0.
    procedure Clear;
    /// Replaces the bytes by all of `Stream` from its start, or by what is left of one that cannot
    /// seek. The position is then 0.
    procedure LoadFromStream(const Stream: TStream);
    /// Replaces the bytes by those of a file. Raises `EFOpenError` when it cannot be opened.
    procedure LoadFromFile(const FileName: string);
    /// Writes all the bytes, whatever the position, to `Stream` at its position.
    procedure SaveToStream(const Stream: TStream);
    /// Writes all the bytes, whatever the position, to a file, replacing an existing one.
    procedure SaveToFile(const FileName: string);
    /// A copy of all the bytes, whatever the position (Puy only). Raises `EOutOfMemory` for more
    /// than an array can hold (2 GB).
    function ToBytes: TBytes;
  end;

  /// A stream in memory held in one `TBytes`, at most 2 GB: raises `EOutOfMemory` beyond. Growing
  /// copies the bytes, unlike in a `TMemoryStream`.
  TBytesStream = class(TMemoryStream)
  private
    function GetBytes: TBytes;
  public
    // An empty stream, or one whose bytes are ABytes (shared with the caller's array until the
    // stream grows).
    constructor Create; overload;
    /// A stream of `ABytes` itself, not a copy: writing to one changes the other until the stream
    /// changes its size.
    constructor Create(const ABytes: TBytes); overload;
    /// The bytes themselves, `Size` of them, not a copy: writing to the array changes the stream
    /// until the stream changes its size.
    property Bytes: TBytes read GetBytes;
  end;

  /// A stream in memory read and written as text in an encoding: UTF-8 without a byte order mark
  /// unless one is given. Not a `TBytesStream`.
  TStringStream = class(TMemoryStream)
  private
    FEncoding: TEncoding;
    FOwnsEncoding: Boolean;
    procedure Init(const AString: string; AEncoding: TEncoding; AOwnsEncoding: Boolean);
    function GetDataString: string;
    function GetBytes: TBytes;
  public
    constructor Create; overload;
    /// A stream of the UTF-8 bytes of `AString`, with the position at its start.
    constructor Create(const AString: string); overload;
    /// A stream of the bytes of `AString` in `AEncoding`, with the position at its start. With
    /// `AOwnsEncoding` the stream frees the encoding, unless it is a standard one.
    constructor Create(
      const AString: string;
      AEncoding: TEncoding;
      AOwnsEncoding: Boolean = True
    ); overload;
    /// A stream of a copy of `ABytes`, read as UTF-8.
    constructor Create(const ABytes: TBytes); overload;
    destructor Destroy; override;
    /// The text of `Count` bytes from the position on, or of those that are left. `Count` is in
    /// bytes, so it can cut a character in two.
    function ReadString(Count: Integer): string;
    /// Writes the text at the position, without a byte order mark.
    procedure WriteString(const AString: string);
    /// All the bytes as text, whatever the position.
    property DataString: string read GetDataString;
    /// A copy of all the bytes.
    property Bytes: TBytes read GetBytes;
    /// The encoding of the text.
    property Encoding: TEncoding read FEncoding;
  end;

const
  /// For `TFileStream`: creates the file, or empties an existing one, to read and write.
  fmCreate = $FF00;
