unit System.Zip;

// Zip archives (docs/spec/stdlib/System.Zip/README.md): the reader of the central directory,
// the entries stored or compressed with DEFLATE (through System.ZLib) and Zip64. An archive is
// read where its central directory says, from the start of the stream whatever its position;
// the totals of its entries are checked against MaxTotalSize and MaxFileCount then, and
// an entry is never inflated past the size the central directory gives. The writer puts each
// entry with its sizes in the local header (no data descriptor) and the central directory at
// Close; it writes no Zip64 records. Extracting to files checks the names of the entries first and
// writes through the directory held open: nothing is written outside it, by a name or by a link.

interface

uses
  System.Classes,
  System.SysUtils;

type
  TZipMode = (zmClosed, zmRead, zmReadWrite, zmWrite);

  TZipCompression = (
    zcStored = 0,
    zcShrunk,
    zcReduce1,
    zcReduce2,
    zcReduce3,
    zcReduce4,
    zcImplode,
    zcTokenize,
    zcDeflate,
    zcDeflate64,
    zcPKImplode,
    zcBZIP2 = 12,
    zcLZMA = 14,
    zcTERSE = 18,
    zcLZ77,
    zcWavePack = 97,
    zcPPMdI1
  );

  // The fields of a header of an entry, as numbers and bytes (not the layout in the file). The
  // sizes and the offset of a Zip64 entry that do not fit are $FFFFFFFF here.
  TZipHeader = record
    MadeByVersion: Word;
    RequiredVersion: Word;
    Flag: Word;
    CompressionMethod: Word;
    ModifiedDateTime: Cardinal;
    CRC32: Cardinal;
    CompressedSize: Cardinal;
    UncompressedSize: Cardinal;
    FileNameLength: Word;
    ExtraFieldLength: Word;
    FileCommentLength: Word;
    DiskNumberStart: Word;
    InternalAttributes: Word;
    ExternalAttributes: Cardinal;
    LocalHeaderOffset: Cardinal;
    // The bytes in the archive's encoding (FileNames and FileComment give the text)
    FileName: TBytes;
    ExtraField: TBytes;
    FileComment: TBytes;
  end;

  /// What is wrong with an archive, or with what was asked of it. ErrorKind (Puy only) is
  /// ekPathEscapes when an entry was refused because a link leads it out of the directory to
  /// extract to, and ekNone otherwise.
  EZipException = class(Exception)
  private
    FErrorKind: TIOErrorKind;
  public
    property ErrorKind: TIOErrorKind read FErrorKind write FErrorKind;
  end;

  TZipFile = class
  private
    type
      // The stream of an open archive, shared with the streams Read returns: they read while
      // Generation is the one they were made at (Close and every Read move it on).
      TSource = class(TRefObject)
      public
        Stream: TStream;
        Generation: Integer;
      end;

      TEntry = record
        Header: TZipHeader;
        Name: string;
        Comment: string;
        // The sizes and the offset, with the values of the Zip64 field
        CompressedSize: Int64;
        UncompressedSize: Int64;
        LocalOffset: Int64;
        // Whether the sizes came from the Zip64 field (the data descriptor has 8-byte sizes)
        Zip64: Boolean;
      end;
  private
    FMode: TZipMode;
    FSource: TSource;
    FOwnsStream: Boolean;
    FEntries: TArray<TEntry>;
    // Where the central directory starts: the data of the entries ends before it
    FCentralOffset: Int64;
    FComment: string;
    // The comment of the archive as it is written (the bytes read, or the text set encoded)
    FCommentBytes: TBytes;
    FMaxTotalSize: Int64;
    FMaxFileCount: Integer;
    FUTF8Support: Boolean;
    // Where the next entry is written (zmWrite and zmReadWrite), and the central directory at
    // Close
    FWritePos: Int64;
    FLocalHeader: TZipHeader;
    procedure ReadCentralDirectory;
    function ReadArchive(const Pos: Int64; Count: Integer): TBytes;
    // EZipException when the archive is closed (XE4 raises it from FileCount as well).
    procedure CheckOpen;
    procedure CheckReadable;
    procedure CheckWritable;
    // The bytes written for a name or a comment: UTF-8, and EZipException for text that is not
    // ASCII when UTF8Support is False.
    function EncodeText(const Text, What: string): TBytes;
    // Writes an entry with the content of Data from its position to its end.
    procedure AddEntry(
      Data: TStream;
      const ArchiveFileName: string;
      Compression: TZipCompression;
      ModifiedDateTime: Cardinal
    );
    procedure WriteCentralDirectory;
    function EntryIndex(const FileName: string): Integer;
    // The index of an entry to read (EZipException in zmWrite), or of any entry.
    function CheckIndex(Index: Integer): Integer;
    function CheckEntryIndex(Index: Integer): Integer;
    // The stream of an entry's content; its local header is left in FLocalHeader.
    function OpenEntry(Index: Integer): TStream;
    // The name of an entry to extract, as a relative path with `/` and without the `/` that ends
    // the name of a directory (EZipException for a name that could reach outside, 7).
    function ExtractPath(Index: Integer): string;
    // Writes the entry whose name ExtractPath checked under Path, which Scope holds open: opened
    // here if it is nil, once there is something to write.
    procedure ExtractEntry(
      Index: Integer;
      const RelPath, Path: string;
      CreateSubdirs: Boolean;
      var Scope: IDirectoryScope
    );
    function GetFileCount: Integer;
    function GetFileNames: TArray<string>;
    function GetFileInfos: TArray<TZipHeader>;
    function GetFileInfo(Index: Integer): TZipHeader;
    function GetFileComment(Index: Integer): string;
    procedure SetFileComment(Index: Integer; const Value: string);
    procedure SetUTF8Support(Value: Boolean);
    function GetComment: string;
    procedure SetComment(const Value: string);
    procedure SetMaxTotalSize(const Value: Int64);
    procedure SetMaxFileCount(Value: Integer);
  public
    constructor Create;
    destructor Destroy; override;

    // Whether the file opens as an archive (False, with no exception, when it does not).
    class function IsValid(const ZipFileName: string): Boolean; static;
    // Extracts every entry of the archive to Path.
    class procedure ExtractZipFile(const ZipFileName: string; const Path: string); static;
    // Writes an archive of the files under Path, named by their paths relative to it with `/`,
    // and of its empty directories (names ending with `/`), in the order of those names; the
    // archive itself is left out when it is under Path.
    class procedure ZipDirectoryContents(
      const ZipFileName: string;
      const Path: string;
      Compression: TZipCompression = TZipCompression.zcDeflate
    ); static;

    procedure Open(const ZipFileName: string; OpenMode: TZipMode); overload;
    procedure Open(ZipFileStream: TStream; OpenMode: TZipMode); overload;
    procedure Close;

    // Writes the entry to a file under Path (the current directory when it is empty), under the
    // directories of its name with CreateSubdirs, directly in Path without. A name ending with
    // `/` is a directory.
    procedure Extract(
      const FileName: string;
      const Path: string = '';
      CreateSubdirs: Boolean = True
    ); overload;
    procedure Extract(Index: Integer; const Path: string = ''; CreateSubdirs: Boolean = True);
        overload;
    // Extracts every entry in the order of the archive, once all their names are checked.
    procedure ExtractAll(const Path: string = '');

    procedure Read(const FileName: string; out Bytes: TBytes); overload;
    procedure Read(Index: Integer; out Bytes: TBytes); overload;
    // A stream of the entry's content, for the caller to keep, and its local header. It reads
    // the archive's stream: it fails once the archive is closed, read again or added to.
    procedure Read(
      const FileName: string;
      out Stream: TStream;
      out LocalHeader: TZipHeader
    ); overload;
    procedure Read(Index: Integer; out Stream: TStream; out LocalHeader: TZipHeader); overload;

    // Adds the content of a file; the name of the entry is the file's name without its directory
    // when ArchiveFileName is empty, and its time the file's last write time.
    procedure Add(
      const FileName: string;
      const ArchiveFileName: string = '';
      Compression: TZipCompression = TZipCompression.zcDeflate
    ); overload;
    // Adds the bytes, or the content of the stream from its position to its end, at the local
    // time of now.
    procedure Add(
      Data: TBytes;
      const ArchiveFileName: string;
      Compression: TZipCompression = TZipCompression.zcDeflate
    ); overload;
    procedure Add(
      Data: TStream;
      const ArchiveFileName: string;
      Compression: TZipCompression = TZipCompression.zcDeflate
    ); overload;

    // The first entry whose name is FileName, ignoring case; -1 when there is none.
    function IndexOf(const FileName: string): Integer;

    property Mode: TZipMode read FMode;
    property FileCount: Integer read GetFileCount;
    property FileNames: TArray<string> read GetFileNames;
    property FileInfos: TArray<TZipHeader> read GetFileInfos;
    property FileInfo[Index: Integer]: TZipHeader read GetFileInfo;
    property FileComment[Index: Integer]: string read GetFileComment write SetFileComment;
    property Comment: string read GetComment write SetComment;
    // Whether names and comments are written as UTF-8 with bit 11, or only ASCII without it; set
    // while open for writing and before any entry. Reading does not depend on it.
    property UTF8Support: Boolean read FUTF8Support write SetUTF8Support;

    // The limits checked when an archive is opened (Puy only): the total of the sizes of the
    // entries once extracted, and the number of entries.
    property MaxTotalSize: Int64 read FMaxTotalSize write SetMaxTotalSize;
    property MaxFileCount: Integer read FMaxFileCount write SetMaxFileCount;
  end;

// The name of the compression method ('Stored', 'Deflated', ...).
function TZipCompressionToString(Compression: TZipCompression): string;

implementation

uses
  System.Generics.Collections,
  System.IOUtils,
  System.ZLib,
  System.ZLib.Native;

const
  LocalHeaderSignature = $04034B50;
  CentralHeaderSignature = $02014B50;
  EndSignature = $06054B50;
  Zip64EndSignature = $06064B50;
  Zip64LocatorSignature = $07064B50;
  DescriptorSignature = $08074B50;

  LocalHeaderSize = 30;
  CentralHeaderSize = 46;
  EndSize = 22;
  Zip64EndSize = 56;
  Zip64LocatorSize = 20;
  MaxCommentLength = 65535;

  Zip64ExtraId = 1;
  FlagEncrypted = 1;
  FlagDescriptor = 8;
  FlagStrongEncryption = 64;
  FlagUtf8 = 2048;

  MethodStored = 0;
  MethodDeflate = 8;

  // The version written as made by (MS-DOS) and needed to extract (2.0: DEFLATE)
  WrittenVersion = 20;
  // The limits of the fields written without Zip64
  MaxWrittenValue = $FFFFFFFF;
  MaxWrittenEntries = $FFFF;
  MaxFieldLength = $FFFF;

  DefaultMaxTotalSize = 64 * 1024 * 1024;
  DefaultMaxFileCount = 10000;
  ChunkSize = 32 * 1024;

  // The characters of the bytes $80..$FF in code page 437, the encoding of the names without
  // bit 11 that are not UTF-8 (the bytes below $80 are ASCII)
  Cp437High: array[0..127] of Word = (
    $00C7,
    $00FC,
    $00E9,
    $00E2,
    $00E4,
    $00E0,
    $00E5,
    $00E7,
    $00EA,
    $00EB,
    $00E8,
    $00EF,
    $00EE,
    $00EC,
    $00C4,
    $00C5,
    $00C9,
    $00E6,
    $00C6,
    $00F4,
    $00F6,
    $00F2,
    $00FB,
    $00F9,
    $00FF,
    $00D6,
    $00DC,
    $00A2,
    $00A3,
    $00A5,
    $20A7,
    $0192,
    $00E1,
    $00ED,
    $00F3,
    $00FA,
    $00F1,
    $00D1,
    $00AA,
    $00BA,
    $00BF,
    $2310,
    $00AC,
    $00BD,
    $00BC,
    $00A1,
    $00AB,
    $00BB,
    $2591,
    $2592,
    $2593,
    $2502,
    $2524,
    $2561,
    $2562,
    $2556,
    $2555,
    $2563,
    $2551,
    $2557,
    $255D,
    $255C,
    $255B,
    $2510,
    $2514,
    $2534,
    $252C,
    $251C,
    $2500,
    $253C,
    $255E,
    $255F,
    $255A,
    $2554,
    $2569,
    $2566,
    $2560,
    $2550,
    $256C,
    $2567,
    $2568,
    $2564,
    $2565,
    $2559,
    $2558,
    $2552,
    $2553,
    $256B,
    $256A,
    $2518,
    $250C,
    $2588,
    $2584,
    $258C,
    $2590,
    $2580,
    $03B1,
    $00DF,
    $0393,
    $03C0,
    $03A3,
    $03C3,
    $00B5,
    $03C4,
    $03A6,
    $0398,
    $03A9,
    $03B4,
    $221E,
    $03C6,
    $03B5,
    $2229,
    $2261,
    $00B1,
    $2265,
    $2264,
    $2320,
    $2321,
    $00F7,
    $2248,
    $00B0,
    $2219,
    $00B7,
    $221A,
    $207F,
    $00B2,
    $25A0,
    $00A0
  );

function TZipCompressionToString(Compression: TZipCompression): string;
begin
  case Compression of
    TZipCompression.zcStored: Result := 'Stored';
    TZipCompression.zcShrunk: Result := 'Shrunk';
    TZipCompression.zcReduce1: Result := 'Reduced1';
    TZipCompression.zcReduce2: Result := 'Reduced2';
    TZipCompression.zcReduce3: Result := 'Reduced3';
    TZipCompression.zcReduce4: Result := 'Reduced4';
    TZipCompression.zcImplode: Result := 'Imploded';
    TZipCompression.zcTokenize: Result := 'Tokenized';
    TZipCompression.zcDeflate: Result := 'Deflated';
    TZipCompression.zcDeflate64: Result := 'Deflated64';
    TZipCompression.zcPKImplode: Result := 'Imploded(TERSE)';
    TZipCompression.zcBZIP2: Result := 'BZIP2';
    TZipCompression.zcLZMA: Result := 'LZMA';
    TZipCompression.zcTERSE: Result := 'TERSE';
    TZipCompression.zcLZ77: Result := 'LZ77';
    TZipCompression.zcWavePack: Result := 'WavPack';
    TZipCompression.zcPPMdI1: Result := 'PPMd version I, Rev 1';
  else
    Result := 'Unknown';
  end;
end;

procedure Invalid(const What: string);
begin
  raise EZipException.Create('invalid zip file: ' + What);
end;

function GetU16(const B: TBytes; P: Integer): Cardinal;
begin
  Result := Cardinal(B[P]) or (Cardinal(B[P + 1]) shl 8);
end;

function GetU32(const B: TBytes; P: Integer): Cardinal;
begin
  Result := Cardinal(B[P]) or (Cardinal(B[P + 1]) shl 8) or (Cardinal(B[P + 2]) shl 16) or
      (Cardinal(B[P + 3]) shl 24);
end;

// An 8-byte size or offset; one past High(Int64) is not a size of an archive.
function GetU64(const B: TBytes; P: Integer): Int64;
begin
  var High32 := GetU32(B, P + 4);
  if High32 > $7FFFFFFF then
    Invalid('a Zip64 value is out of range');
  Result := (Int64(High32) shl 32) or Int64(GetU32(B, P));
end;

// Count bytes of Stream from Pos; invalid when the stream ends first.
function ReadAt(Stream: TStream; const Pos: Int64; Count: Integer): TBytes;
begin
  SetLength(Result, Count);
  Stream.Position := Pos;
  var Done := 0;
  while Done < Count do
  begin
    var N := Stream.Read(Result, Done, Count - Done);
    if N = 0 then
      Invalid('unexpected end of the archive');
    Inc(Done, N);
  end;
end;

procedure PutU16(var B: TBytes; P: Integer; Value: Cardinal);
begin
  B[P] := Byte(Value and $FF);
  B[P + 1] := Byte((Value shr 8) and $FF);
end;

procedure PutU32(var B: TBytes; P: Integer; Value: Cardinal);
begin
  PutU16(B, P, Value and $FFFF);
  PutU16(B, P + 2, Value shr 16);
end;

// The MS-DOS date and time of a local time (the date in the high word, the time in the low
// word, in 2 seconds): the years 1980 to 2107, times outside them at the nearer end.
function DateTimeToDos(const T: TDateTime): Cardinal;
var
  Year, Month, Day, Hour, Minute, Second, MSec: Word;
begin
  DecodeDate(T, Year, Month, Day);
  DecodeTime(T, Hour, Minute, Second, MSec);
  if Year < 1980 then
    Exit((Cardinal(1) shl 21) or (Cardinal(1) shl 16));
  if Year > 2107 then
    Exit(
      (Cardinal(2107 - 1980) shl 25) or (Cardinal(12) shl 21) or (Cardinal(31) shl 16) or
          (Cardinal(23) shl 11) or (Cardinal(59) shl 5) or Cardinal(29)
    );
  Result := (Cardinal(Year - 1980) shl 25) or (Cardinal(Month) shl 21) or
      (Cardinal(Day) shl 16) or (Cardinal(Hour) shl 11) or (Cardinal(Minute) shl 5) or
      Cardinal((Second * 1000 + MSec) div 2000);
end;

function IsAscii(const S: string): Boolean;
begin
  for var C in S do
    if Ord(C) > $7F then
      Exit(False);
  Result := True;
end;

function DecodeCp437(const Bytes: TBytes): string;
begin
  var Builder := TStringBuilder.Create(Length(Bytes));
  try
    for var B in Bytes do
      if B < $80 then
        Builder.Append(Char(B))
      else
        Builder.Append(Char(Cp437High[B - $80]));
    Result := Builder.ToString;
  finally
    Builder.Free;
  end;
end;

// A name or comment: UTF-8 with bit 11 (What names it when it is not), otherwise UTF-8 when it
// is valid UTF-8 and code page 437 when it is not (4.1).
function DecodeText(const Bytes: TBytes; Utf8: Boolean; const What: string): string;
begin
  try
    Result := TEncoding.UTF8Strict.GetString(Bytes);
  except
    on EEncodingError do
    begin
      if Utf8 then
        raise EZipException.Create('invalid UTF-8 in ' + What);
      Result := DecodeCp437(Bytes);
    end;
  end;
end;

type
  // The bytes of an entry's data in the archive's stream, read forward while the archive's
  // source is at the generation the stream was made at.
  TZipRangeStream = class(TStream)
  private
    FSource: TZipFile.TSource;
    FGeneration: Integer;
    FPosition: Int64;
    FEnd: Int64;
  protected
    function GetCanSeek: Boolean; override;
  public
    constructor Create(Source: TZipFile.TSource; const Start, Count: Int64);
    function Read(var Buffer: TBytes; Offset, Count: Integer): Integer; overload; override;
    function Write(const Buffer: TBytes; Offset, Count: Integer): Integer; overload; override;
    function Seek(const Offset: Int64; Origin: TSeekOrigin): Int64; override;
    // EZipException once the archive is closed, read again or added to.
    procedure CheckValid;
  end;

  // Where the encoder of an entry writes: the archive's stream until the entry fails, then
  // nowhere (the encoder still flushes its last block when it is released).
  TZipSinkStream = class(TStream)
  private
    FDest: TStream;
  protected
    function GetCanSeek: Boolean; override;
  public
    constructor Create(Dest: TStream);
    function Read(var Buffer: TBytes; Offset, Count: Integer): Integer; overload; override;
    function Write(const Buffer: TBytes; Offset, Count: Integer): Integer; overload; override;
    function Seek(const Offset: Int64; Origin: TSeekOrigin): Int64; override;
    // Drops what is written from now on.
    procedure Detach;
  end;

  // The check of an entry's content as it is read: its size against the central directory's,
  // then its CRC-32.
  TZipEntryCheck = record
    Name: string;
    Remaining: Int64;
    Expected: Cardinal;
    Crc: Cardinal;
    // The message of the first failure: a stream that failed fails again on every read
    Failure: string;
    procedure Init(const AName: string; const Size: Int64; ExpectedCrc: Cardinal);
    procedure Update(const Buffer: TBytes; Offset, Count: Integer);
    procedure Fail(const MessageText: string);
    procedure CheckFailure;
    procedure SizeMismatch;
    procedure Finish;
  end;

  // A stored entry's content.
  TZipStoredStream = class(TStream)
  private
    FRange: TZipRangeStream;
    FCheck: TZipEntryCheck;
    FPosition: Int64;
    FDone: Boolean;
  protected
    function GetCanSeek: Boolean; override;
  public
    constructor Create(Range: TZipRangeStream; const Check: TZipEntryCheck);
    function Read(var Buffer: TBytes; Offset, Count: Integer): Integer; overload; override;
    function Write(const Buffer: TBytes; Offset, Count: Integer): Integer; overload; override;
    function Seek(const Offset: Int64; Origin: TSeekOrigin): Int64; override;
  end;

  // A DEFLATE entry's content: a decompression stream of raw DEFLATE that stops at the size
  // of the central directory and reports broken data as EZipException.
  TZipInflateStream = class(TZDecompressionStream)
  private
    FRange: TZipRangeStream;
    FCheck: TZipEntryCheck;
    FDone: Boolean;
    procedure Finish;
  public
    constructor Create(Range: TZipRangeStream; const Check: TZipEntryCheck);
    function Read(var Buffer: TBytes; Offset, Count: Integer): Integer; overload; override;
  end;

procedure CheckGeneration(Source: TZipFile.TSource; Generation: Integer);
begin
  if (Source.Stream = nil) or (Source.Generation <> Generation) then
    raise EZipException.Create(
      'the entry stream is no longer valid: the zip file was closed, read again or added to'
    );
end;

{ TZipRangeStream }

constructor TZipRangeStream.Create(Source: TZipFile.TSource; const Start, Count: Int64);
begin
  inherited Create;
  FSource := Source;
  FGeneration := Source.Generation;
  FPosition := Start;
  FEnd := Start + Count;
end;

function TZipRangeStream.GetCanSeek: Boolean;
begin
  Result := False;
end;

function TZipRangeStream.Read(var Buffer: TBytes; Offset, Count: Integer): Integer;
begin
  CheckBufferRange(Buffer, Offset, Count);
  CheckValid;
  var N := FEnd - FPosition;
  if N > Count then
    N := Count;
  if N <= 0 then
    Exit(0);
  FSource.Stream.Position := FPosition;
  Result := FSource.Stream.Read(Buffer, Offset, Integer(N));
  Inc(FPosition, Result);
end;

procedure TZipRangeStream.CheckValid;
begin
  CheckGeneration(FSource, FGeneration);
end;

function TZipRangeStream.Write(const Buffer: TBytes; Offset, Count: Integer): Integer;
begin
  raise EStreamError.Create('the entry stream is read-only');
end;

function TZipRangeStream.Seek(const Offset: Int64; Origin: TSeekOrigin): Int64;
begin
  raise EStreamError.Create('the entry stream cannot seek');
end;

{ TZipSinkStream }

constructor TZipSinkStream.Create(Dest: TStream);
begin
  inherited Create;
  FDest := Dest;
end;

function TZipSinkStream.GetCanSeek: Boolean;
begin
  Result := False;
end;

function TZipSinkStream.Read(var Buffer: TBytes; Offset, Count: Integer): Integer;
begin
  raise EStreamError.Create('the entry sink is write-only');
end;

function TZipSinkStream.Write(const Buffer: TBytes; Offset, Count: Integer): Integer;
begin
  CheckBufferRange(Buffer, Offset, Count);
  if FDest <> nil then
    FDest.WriteBuffer(Buffer, Offset, Count);
  Result := Count;
end;

function TZipSinkStream.Seek(const Offset: Int64; Origin: TSeekOrigin): Int64;
begin
  raise EStreamError.Create('the entry sink cannot seek');
end;

procedure TZipSinkStream.Detach;
begin
  FDest := nil;
end;

{ TZipEntryCheck }

procedure TZipEntryCheck.Init(const AName: string; const Size: Int64; ExpectedCrc: Cardinal);
begin
  Name := AName;
  Remaining := Size;
  Expected := ExpectedCrc;
  Crc := 0;
  Failure := '';
end;

procedure TZipEntryCheck.Update(const Buffer: TBytes; Offset, Count: Integer);
begin
  if Count > Remaining then
    SizeMismatch;
  Crc := UpdateCrc32(Crc, Buffer, Offset, Count);
  Dec(Remaining, Count);
end;

procedure TZipEntryCheck.Fail(const MessageText: string);
begin
  Failure := MessageText;
  raise EZipException.Create(MessageText);
end;

procedure TZipEntryCheck.CheckFailure;
begin
  if Failure <> '' then
    raise EZipException.Create(Failure);
end;

procedure TZipEntryCheck.SizeMismatch;
begin
  Fail(
    'the size of the entry "' + Name +
        '" does not match the central directory'
  );
end;

procedure TZipEntryCheck.Finish;
begin
  if Crc <> Expected then
    Fail('CRC-32 mismatch in the entry "' + Name + '"');
end;

{ TZipStoredStream }

constructor TZipStoredStream.Create(Range: TZipRangeStream; const Check: TZipEntryCheck);
begin
  inherited Create;
  FRange := Range;
  FCheck := Check;
end;

function TZipStoredStream.GetCanSeek: Boolean;
begin
  Result := False;
end;

function TZipStoredStream.Read(var Buffer: TBytes; Offset, Count: Integer): Integer;
begin
  CheckBufferRange(Buffer, Offset, Count);
  // Before the decoder, which may answer from its read-ahead without asking the range, and
  // before the end of a stream read to the end
  FRange.CheckValid;
  FCheck.CheckFailure;
  Result := 0;
  if FDone then
    Exit;
  var N := FCheck.Remaining;
  if N > Count then
    N := Count;
  while Result < N do
  begin
    var Got := FRange.Read(Buffer, Offset + Result, Integer(N) - Result);
    if Got = 0 then
      FCheck.SizeMismatch;
    Inc(Result, Got);
  end;
  FCheck.Update(Buffer, Offset, Result);
  Inc(FPosition, Result);
  if FCheck.Remaining = 0 then
  begin
    FCheck.Finish;
    FDone := True;
  end;
end;

function TZipStoredStream.Write(const Buffer: TBytes; Offset, Count: Integer): Integer;
begin
  raise EStreamError.Create('the entry stream is read-only');
end;

function TZipStoredStream.Seek(const Offset: Int64; Origin: TSeekOrigin): Int64;
begin
  var Target: Int64;
  case Origin of
    TSeekOrigin.soBeginning: Target := Offset;
    TSeekOrigin.soCurrent: Target := FPosition + Offset;
  else
    raise EStreamError.Create('the entry stream can only seek forward');
  end;
  if Target < FPosition then
    raise EStreamError.Create('the entry stream can only seek forward');
  if Target > FPosition then
  begin
    var Scratch: TBytes;
    SetLength(Scratch, ChunkSize);
    while FPosition < Target do
    begin
      var N := Target - FPosition;
      if N > ChunkSize then
        N := ChunkSize;
      if Read(Scratch, 0, Integer(N)) = 0 then
        Break;
    end;
  end;
  Result := FPosition;
end;

{ TZipInflateStream }

constructor TZipInflateStream.Create(Range: TZipRangeStream; const Check: TZipEntryCheck);
begin
  inherited Create(Range, -15);
  FRange := Range;
  FCheck := Check;
end;

// At the size of the central directory: the DEFLATE data must end there, with its CRC-32.
procedure TZipInflateStream.Finish;
begin
  var Probe: TBytes;
  SetLength(Probe, 1);
  if inherited Read(Probe, 0, 1) <> 0 then
    FCheck.SizeMismatch;
  FCheck.Finish;
  FDone := True;
end;

function TZipInflateStream.Read(var Buffer: TBytes; Offset, Count: Integer): Integer;
begin
  CheckBufferRange(Buffer, Offset, Count);
  // Before the decoder, which may answer from its read-ahead without asking the range, and
  // before the end of a stream read to the end
  FRange.CheckValid;
  FCheck.CheckFailure;
  Result := 0;
  if FDone then
    Exit;
  try
    var N := FCheck.Remaining;
    if N > Count then
      N := Count;
    if N > 0 then
    begin
      Result := inherited Read(Buffer, Offset, Integer(N));
      if Result < N then
        FCheck.SizeMismatch;
      FCheck.Update(Buffer, Offset, Result);
    end;
    if FCheck.Remaining = 0 then
      Finish;
  except
    on E: EZLibError do
      FCheck.Fail('invalid compressed data in the entry "' + FCheck.Name + '": ' + E.Message);
  end;
end;

{ TZipFile }

constructor TZipFile.Create;
begin
  inherited Create;
  FMode := TZipMode.zmClosed;
  FMaxTotalSize := DefaultMaxTotalSize;
  FMaxFileCount := DefaultMaxFileCount;
  FUTF8Support := True;
end;

destructor TZipFile.Destroy;
begin
  try
    Close;
  finally
    inherited Destroy;
  end;
end;

class function TZipFile.IsValid(const ZipFileName: string): Boolean;
begin
  var Zip := TZipFile.Create;
  try
    try
      Zip.Open(ZipFileName, TZipMode.zmRead);
      Result := True;
    except
      Result := False;
    end;
  finally
    Zip.Free;
  end;
end;

procedure CheckOpenMode(OpenMode: TZipMode);
begin
  if OpenMode = TZipMode.zmClosed then
    raise EZipException.Create('invalid zip mode');
end;

procedure TZipFile.Open(const ZipFileName: string; OpenMode: TZipMode);
begin
  Close;
  CheckOpenMode(OpenMode);
  var FileMode: Word;
  case OpenMode of
    TZipMode.zmRead: FileMode := fmOpenRead;
    TZipMode.zmWrite: FileMode := fmCreate;
  else
    FileMode := fmOpenReadWrite;
  end;
  var Stream := TFileStream.Create(ZipFileName, FileMode);
  try
    Open(Stream, OpenMode);
  except
    Stream.Close;
    raise;
  end;
  FOwnsStream := True;
end;

procedure TZipFile.Open(ZipFileStream: TStream; OpenMode: TZipMode);
begin
  Close;
  CheckOpenMode(OpenMode);
  if ZipFileStream = nil then
    raise EArgumentNilException.Create('the zip file stream is nil');
  FSource := TSource.Create;
  FSource.Stream := ZipFileStream;
  try
    if OpenMode = TZipMode.zmWrite then
    begin
      // From the start, where the reader reads the archive from (as XE4 writes)
      FWritePos := 0;
      FCentralOffset := FWritePos;
    end
    else
    begin
      ReadCentralDirectory;
      FWritePos := FCentralOffset;
    end;
  except
    FSource.Stream := nil;
    FSource := nil;
    FEntries := nil;
    FComment := '';
    FCommentBytes := nil;
    raise;
  end;
  FMode := OpenMode;
end;

procedure TZipFile.Close;
begin
  try
    if (FMode = TZipMode.zmWrite) or (FMode = TZipMode.zmReadWrite) then
      WriteCentralDirectory;
  finally
    if FSource <> nil then
    begin
      if FOwnsStream then
        FSource.Stream.Close;
      FSource.Stream := nil;
      Inc(FSource.Generation);
      FSource := nil;
    end;
    FOwnsStream := False;
    FEntries := nil;
    FComment := '';
    FCommentBytes := nil;
    FCentralOffset := 0;
    FWritePos := 0;
    FMode := TZipMode.zmClosed;
  end;
end;

// The end of the central directory record (and the Zip64 one), then the central directory.
procedure TZipFile.ReadCentralDirectory;
begin
  var Size := FSource.Stream.Size;
  if Size < EndSize then
    Invalid('no end of central directory record');
  var TailLength := Size;
  if TailLength > EndSize + MaxCommentLength then
    TailLength := EndSize + MaxCommentLength;
  var TailStart := Size - TailLength;
  var Tail := ReadArchive(TailStart, Integer(TailLength));
  // The last record whose comment reaches the end of the archive
  var At := -1;
  for var I := Integer(TailLength) - EndSize downto 0 do
    if (GetU32(Tail, I) = EndSignature) and
        (I + EndSize + Integer(GetU16(Tail, I + 20)) = Integer(TailLength)) then
    begin
      At := I;
      Break;
    end;
  if At < 0 then
    Invalid('no end of central directory record');
  var EndPos := TailStart + At;
  var Disk := Int64(GetU16(Tail, At + 4));
  var CentralDisk := Int64(GetU16(Tail, At + 6));
  var DiskCount := Int64(GetU16(Tail, At + 8));
  var Count := Int64(GetU16(Tail, At + 10));
  var CentralSize := Int64(GetU32(Tail, At + 12));
  var CentralOffset := Int64(GetU32(Tail, At + 16));
  var CommentBytes := Copy(Tail, At + EndSize, Integer(GetU16(Tail, At + 20)));
  // Where the central directory must end: the Zip64 record, or this one
  var CentralEnd := EndPos;

  if (EndPos >= Zip64LocatorSize) and
      (GetU32(ReadArchive(EndPos - Zip64LocatorSize, 4), 0) = Zip64LocatorSignature) then
  begin
    var Locator := ReadArchive(EndPos - Zip64LocatorSize, Zip64LocatorSize);
    if (GetU32(Locator, 4) <> 0) or (GetU32(Locator, 16) > 1) then
      raise EZipException.Create('multi-disk zip files are not supported');
    var RecordPos := GetU64(Locator, 8);
    if (RecordPos > EndPos - Zip64LocatorSize - Zip64EndSize) then
      Invalid('bad Zip64 end of central directory record');
    var Rec := ReadArchive(RecordPos, Zip64EndSize);
    if (GetU32(Rec, 0) <> Zip64EndSignature) or
        (GetU64(Rec, 4) <> EndPos - Zip64LocatorSize - RecordPos - 12) then
      Invalid('bad Zip64 end of central directory record');
    Disk := GetU32(Rec, 16);
    CentralDisk := GetU32(Rec, 20);
    DiskCount := GetU64(Rec, 24);
    Count := GetU64(Rec, 32);
    CentralSize := GetU64(Rec, 40);
    CentralOffset := GetU64(Rec, 48);
    CentralEnd := RecordPos;
  end;

  if (Disk <> 0) or (CentralDisk <> 0) or (DiskCount <> Count) then
    raise EZipException.Create('multi-disk zip files are not supported');
  if Count > FMaxFileCount then
    raise EZipException.Create(
      'the archive exceeds the limit of ' +
          IntToStr(FMaxFileCount) + ' entries'
    );
  if (CentralSize > CentralEnd) or (CentralOffset <> CentralEnd - CentralSize) or
      (CentralSize < Count * CentralHeaderSize) or (CentralSize > MaxInt) then
    Invalid('bad central directory');
  FCentralOffset := CentralOffset;
  FComment := DecodeText(CommentBytes, False, 'the comment of the archive');
  FCommentBytes := CommentBytes;

  var Dir := ReadArchive(CentralOffset, Integer(CentralSize));
  SetLength(FEntries, Integer(Count));
  var P := 0;
  var Total: Int64 := 0;
  for var Index := 0 to Integer(Count) - 1 do
  begin
    if (P > Length(Dir) - CentralHeaderSize) or (GetU32(Dir, P) <> CentralHeaderSignature) then
      Invalid('bad central directory');
    var H := Default(TZipHeader);
    H.MadeByVersion := GetU16(Dir, P + 4);
    H.RequiredVersion := GetU16(Dir, P + 6);
    H.Flag := GetU16(Dir, P + 8);
    H.CompressionMethod := GetU16(Dir, P + 10);
    H.ModifiedDateTime := GetU32(Dir, P + 12);
    H.CRC32 := GetU32(Dir, P + 16);
    H.CompressedSize := GetU32(Dir, P + 20);
    H.UncompressedSize := GetU32(Dir, P + 24);
    H.FileNameLength := GetU16(Dir, P + 28);
    H.ExtraFieldLength := GetU16(Dir, P + 30);
    H.FileCommentLength := GetU16(Dir, P + 32);
    H.DiskNumberStart := GetU16(Dir, P + 34);
    H.InternalAttributes := GetU16(Dir, P + 36);
    H.ExternalAttributes := GetU32(Dir, P + 38);
    H.LocalHeaderOffset := GetU32(Dir, P + 42);
    Inc(P, CentralHeaderSize);
    var Rest := Integer(H.FileNameLength) + Integer(H.ExtraFieldLength) +
        Integer(H.FileCommentLength);
    if Rest > Length(Dir) - P then
      Invalid('bad central directory');
    H.FileName := Copy(Dir, P, H.FileNameLength);
    H.ExtraField := Copy(Dir, P + H.FileNameLength, H.ExtraFieldLength);
    H.FileComment := Copy(Dir, P + H.FileNameLength + H.ExtraFieldLength, H.FileCommentLength);
    Inc(P, Rest);

    var E := Default(TEntry);
    E.Header := H;
    E.UncompressedSize := H.UncompressedSize;
    E.CompressedSize := H.CompressedSize;
    E.LocalOffset := H.LocalHeaderOffset;
    E.Zip64 := False;
    var DiskStart := Int64(H.DiskNumberStart);
    // The Zip64 field holds the values whose own field is all ones, in this order
    var NeedUncompressed := H.UncompressedSize = $FFFFFFFF;
    var NeedCompressed := H.CompressedSize = $FFFFFFFF;
    var NeedOffset := H.LocalHeaderOffset = $FFFFFFFF;
    var NeedDisk := H.DiskNumberStart = $FFFF;
    if NeedUncompressed or NeedCompressed or NeedOffset or NeedDisk then
    begin
      var X := H.ExtraField;
      var Q := 0;
      var Found := False;
      while Q + 4 <= Length(X) do
      begin
        var Id := GetU16(X, Q);
        var Len := Integer(GetU16(X, Q + 2));
        if Q + 4 + Len > Length(X) then
          Break;
        if Id = Zip64ExtraId then
        begin
          var R := Q + 4;
          var Last := R + Len;
          if NeedUncompressed then
          begin
            if R + 8 > Last then
              Invalid('bad Zip64 extra field');
            E.UncompressedSize := GetU64(X, R);
            Inc(R, 8);
          end;
          if NeedCompressed then
          begin
            if R + 8 > Last then
              Invalid('bad Zip64 extra field');
            E.CompressedSize := GetU64(X, R);
            Inc(R, 8);
          end;
          if NeedOffset then
          begin
            if R + 8 > Last then
              Invalid('bad Zip64 extra field');
            E.LocalOffset := GetU64(X, R);
            Inc(R, 8);
          end;
          if NeedDisk then
          begin
            if R + 4 > Last then
              Invalid('bad Zip64 extra field');
            DiskStart := GetU32(X, R);
          end;
          Found := True;
          Break;
        end;
        Q := Q + 4 + Len;
      end;
      if not Found then
        Invalid('bad Zip64 extra field');
      E.Zip64 := NeedUncompressed or NeedCompressed;
    end;
    if DiskStart <> 0 then
      raise EZipException.Create('multi-disk zip files are not supported');
    if E.LocalOffset > CentralOffset - LocalHeaderSize then
      Invalid('the entry data is outside the archive');
    if E.UncompressedSize > FMaxTotalSize - Total then
      raise EZipException.Create(
        'the archive exceeds the size limit of ' +
            IntToStr(FMaxTotalSize) + ' bytes'
      );
    Inc(Total, E.UncompressedSize);
    var Utf8 := (H.Flag and FlagUtf8) <> 0;
    E.Name := DecodeText(H.FileName, Utf8, 'the name of an entry');
    E.Comment := DecodeText(H.FileComment, Utf8, 'the comment of an entry');
    FEntries[Index] := E;
  end;
  if P <> Length(Dir) then
    Invalid('bad central directory');
end;

function TZipFile.ReadArchive(const Pos: Int64; Count: Integer): TBytes;
begin
  Result := ReadAt(FSource.Stream, Pos, Count);
end;

procedure TZipFile.CheckOpen;
begin
  if FMode = TZipMode.zmClosed then
    raise EZipException.Create('the zip file is not open');
end;

procedure TZipFile.CheckReadable;
begin
  CheckOpen;
  if FMode = TZipMode.zmWrite then
    raise EZipException.Create('the zip file is open for writing');
end;

procedure TZipFile.CheckWritable;
begin
  CheckOpen;
  if FMode = TZipMode.zmRead then
    raise EZipException.Create('the zip file is open for reading');
end;

function TZipFile.EncodeText(const Text, What: string): TBytes;
begin
  if not FUTF8Support and not IsAscii(Text) then
    raise EZipException.Create(What + ' is not ASCII and UTF8Support is False');
  Result := TEncoding.UTF8.GetBytes(Text);
  if Length(Result) > MaxFieldLength then
    raise EZipException.Create(What + ' is longer than 65535 bytes');
end;

procedure TZipFile.AddEntry(
  Data: TStream;
  const ArchiveFileName: string;
  Compression: TZipCompression;
  ModifiedDateTime: Cardinal
);
begin
  CheckWritable;
  if Data = nil then
    raise EArgumentNilException.Create('the data stream is nil');
  var Method := Cardinal(Ord(Compression));
  if (Method <> MethodStored) and (Method <> MethodDeflate) then
    raise EZipException.Create('unsupported compression method ' + IntToStr(Method));
  var Name := EncodeText(ArchiveFileName, 'the name "' + ArchiveFileName + '"');
  if Length(FEntries) >= MaxWrittenEntries then
    raise EZipException.Create(
      'the archive cannot hold more than 65535 entries without Zip64'
    );
  var Start := FWritePos;
  if Start > MaxWrittenValue then
    raise EZipException.Create('the archive is too large to write without Zip64');

  // The local header is written again once the sizes and the CRC-32 are known
  var Header: TBytes;
  SetLength(Header, LocalHeaderSize + Length(Name));
  PutU32(Header, 0, LocalHeaderSignature);
  PutU16(Header, 4, WrittenVersion);
  var Flag: Cardinal := 0;
  if FUTF8Support then
    Flag := FlagUtf8;
  PutU16(Header, 6, Flag);
  PutU16(Header, 8, Method);
  PutU32(Header, 10, ModifiedDateTime);
  PutU16(Header, 26, Length(Name));
  for var I := 0 to High(Name) do
    Header[LocalHeaderSize + I] := Name[I];
  var Dest := FSource.Stream;
  // Streams Read returned read the archive's stream from where they are
  Inc(FSource.Generation);
  Dest.Position := Start;
  Dest.WriteBuffer(Header, Length(Header));
  var DataStart := Dest.Position;

  var Crc: Cardinal := 0;
  var Size: Int64 := 0;
  var Buffer: TBytes;
  SetLength(Buffer, ChunkSize);
  var Sink: TZipSinkStream := nil;
  var Deflater: TZCompressionStream := nil;
  if Method = MethodDeflate then
  begin
    Sink := TZipSinkStream.Create(Dest);
    Deflater := TZCompressionStream.Create(TZCompressionLevel.zcDefault, Sink, -15);
  end;
  try
    try
      repeat
        var N := Data.Read(Buffer, 0, ChunkSize);
        if N > 0 then
        begin
          Crc := UpdateCrc32(Crc, Buffer, 0, N);
          Inc(Size, N);
          if Size > MaxWrittenValue then
            raise EZipException.Create(
              'the entry "' + ArchiveFileName + '" is too large to write without Zip64'
            );
          if Deflater <> nil then
            Deflater.WriteBuffer(Buffer, 0, N)
          else
            Dest.WriteBuffer(Buffer, 0, N);
        end;
      until N = 0;
      if Deflater <> nil then
        Deflater.Close;
    except
      // The entry is dropped: its encoder does not write its last block when it is released
      if Sink <> nil then
        Sink.Detach;
      raise;
    end;
  finally
    Deflater := nil;
  end;
  var DataEnd := Dest.Position;
  var Compressed := DataEnd - DataStart;
  if Compressed > MaxWrittenValue then
    raise EZipException.Create(
      'the entry "' + ArchiveFileName + '" is too large to write without Zip64'
    );

  PutU32(Header, 14, Crc);
  PutU32(Header, 18, Cardinal(Compressed));
  PutU32(Header, 22, Cardinal(Size));
  Dest.Position := Start;
  Dest.WriteBuffer(Header, LocalHeaderSize);
  Dest.Position := DataEnd;

  var E := Default(TEntry);
  E.Header.MadeByVersion := WrittenVersion;
  E.Header.RequiredVersion := WrittenVersion;
  E.Header.Flag := Flag;
  E.Header.CompressionMethod := Method;
  E.Header.ModifiedDateTime := ModifiedDateTime;
  E.Header.CRC32 := Crc;
  E.Header.CompressedSize := Cardinal(Compressed);
  E.Header.UncompressedSize := Cardinal(Size);
  E.Header.FileNameLength := Length(Name);
  E.Header.LocalHeaderOffset := Cardinal(Start);
  E.Header.FileName := Name;
  E.Name := ArchiveFileName;
  E.CompressedSize := Compressed;
  E.UncompressedSize := Size;
  E.LocalOffset := Start;
  FEntries := FEntries + [E];
  FWritePos := DataEnd;
  // The data of the entries ends here until the central directory is written
  FCentralOffset := DataEnd;
end;

// The local time of now, or 1980-01-01 00:00 when the host has no clock.
function NowForEntry: Cardinal;
begin
  try
    Result := DateTimeToDos(Now);
  except
    on ENotSupportedException do
      Result := DateTimeToDos(0);
  end;
end;

procedure TZipFile.Add(
  const FileName: string;
  const ArchiveFileName: string;
  Compression: TZipCompression
);
begin
  CheckWritable;
  var Name := ArchiveFileName;
  if Name = '' then
    Name := ExtractFileName(FileName);
  var Source := TFileStream.Create(FileName, fmOpenRead);
  try
    AddEntry(Source, Name, Compression, DateTimeToDos(TFile.GetLastWriteTime(FileName)));
  finally
    Source.Close;
  end;
end;

procedure TZipFile.Add(
  Data: TBytes;
  const ArchiveFileName: string;
  Compression: TZipCompression
);
begin
  CheckWritable;
  AddEntry(TBytesStream.Create(Data), ArchiveFileName, Compression, NowForEntry);
end;

procedure TZipFile.Add(
  Data: TStream;
  const ArchiveFileName: string;
  Compression: TZipCompression
);
begin
  AddEntry(Data, ArchiveFileName, Compression, NowForEntry);
end;

// The central directory at the end of the entries, then the end of central directory record;
// the stream ends there.
procedure TZipFile.WriteCentralDirectory;
begin
  var Dir := TBytesStream.Create;
  for var E in FEntries do
  begin
    var H := E.Header;
    var B: TBytes;
    SetLength(B, CentralHeaderSize);
    PutU32(B, 0, CentralHeaderSignature);
    PutU16(B, 4, H.MadeByVersion);
    PutU16(B, 6, H.RequiredVersion);
    PutU16(B, 8, H.Flag);
    PutU16(B, 10, H.CompressionMethod);
    PutU32(B, 12, H.ModifiedDateTime);
    PutU32(B, 16, H.CRC32);
    PutU32(B, 20, H.CompressedSize);
    PutU32(B, 24, H.UncompressedSize);
    PutU16(B, 28, Length(H.FileName));
    PutU16(B, 30, Length(H.ExtraField));
    PutU16(B, 32, Length(H.FileComment));
    PutU16(B, 34, H.DiskNumberStart);
    PutU16(B, 36, H.InternalAttributes);
    PutU32(B, 38, H.ExternalAttributes);
    PutU32(B, 42, H.LocalHeaderOffset);
    B := B + H.FileName + H.ExtraField + H.FileComment;
    Dir.WriteBuffer(B, Length(B));
  end;
  if Length(FEntries) > MaxWrittenEntries then
    raise EZipException.Create(
      'the archive cannot hold more than 65535 entries without Zip64'
    );
  var DirStart := FWritePos;
  var DirSize := Dir.Size;
  if (DirStart > MaxWrittenValue) or (DirSize > MaxWrittenValue - DirStart) then
    raise EZipException.Create('the archive is too large to write without Zip64');
  var Tail: TBytes;
  SetLength(Tail, EndSize);
  PutU32(Tail, 0, EndSignature);
  PutU16(Tail, 8, Length(FEntries));
  PutU16(Tail, 10, Length(FEntries));
  PutU32(Tail, 12, Cardinal(DirSize));
  PutU32(Tail, 16, Cardinal(DirStart));
  PutU16(Tail, 20, Length(FCommentBytes));
  Tail := Tail + FCommentBytes;
  var Dest := FSource.Stream;
  Dest.Position := DirStart;
  Dest.WriteBuffer(Dir.Bytes, Integer(DirSize));
  Dest.WriteBuffer(Tail, Length(Tail));
  if Dest.Size > Dest.Position then
    Dest.Size := Dest.Position;
end;

function TZipFile.EntryIndex(const FileName: string): Integer;
begin
  CheckReadable;
  Result := IndexOf(FileName);
  if Result < 0 then
    raise EZipException.Create('no entry named "' + FileName + '" in the zip file');
end;

function TZipFile.CheckIndex(Index: Integer): Integer;
begin
  CheckReadable;
  Result := CheckEntryIndex(Index);
end;

function TZipFile.CheckEntryIndex(Index: Integer): Integer;
begin
  CheckOpen;
  if (Index < 0) or (Index >= Length(FEntries)) then
    raise EZipException.Create(
      'entry index ' + IntToStr(Index) + ' is out of range (' +
          IntToStr(Length(FEntries)) + ' entries)'
    );
  Result := Index;
end;

// Checks the entry's local header (and its data descriptor) against the central directory and
// makes the stream of its content.
function TZipFile.OpenEntry(Index: Integer): TStream;
begin
  CheckIndex(Index);
  var E := FEntries[Index];
  var H := E.Header;
  if (H.Flag and (FlagEncrypted or FlagStrongEncryption)) <> 0 then
    raise EZipException.Create('encrypted entries are not supported');
  if (H.CompressionMethod <> MethodStored) and (H.CompressionMethod <> MethodDeflate) then
    raise EZipException.Create(
      'unsupported compression method ' +
          IntToStr(H.CompressionMethod)
    );

  var Local := ReadArchive(E.LocalOffset, LocalHeaderSize);
  if GetU32(Local, 0) <> LocalHeaderSignature then
    Invalid('bad local header');
  var L := Default(TZipHeader);
  L.RequiredVersion := GetU16(Local, 4);
  L.Flag := GetU16(Local, 6);
  L.CompressionMethod := GetU16(Local, 8);
  L.ModifiedDateTime := GetU32(Local, 10);
  L.CRC32 := GetU32(Local, 14);
  L.CompressedSize := GetU32(Local, 18);
  L.UncompressedSize := GetU32(Local, 22);
  L.FileNameLength := GetU16(Local, 26);
  L.ExtraFieldLength := GetU16(Local, 28);
  var DataStart := E.LocalOffset + LocalHeaderSize + L.FileNameLength + L.ExtraFieldLength;
  if (DataStart > FCentralOffset) or (E.CompressedSize > FCentralOffset - DataStart) then
    Invalid('the entry data is outside the archive');
  var Names := ReadArchive(
    E.LocalOffset + LocalHeaderSize,
    Integer(L.FileNameLength) + Integer(L.ExtraFieldLength)
  );
  L.FileName := Copy(Names, 0, L.FileNameLength);
  L.ExtraField := Copy(Names, L.FileNameLength, L.ExtraFieldLength);
  if not KeyEquals(L.FileName, H.FileName) or (L.CompressionMethod <> H.CompressionMethod) then
    Invalid('the local header does not match the central directory');

  if (H.Flag and FlagDescriptor) = 0 then
  begin
    var LocalCompressed := Int64(L.CompressedSize);
    var LocalUncompressed := Int64(L.UncompressedSize);
    if (L.CompressedSize = $FFFFFFFF) or (L.UncompressedSize = $FFFFFFFF) then
    begin
      // The Zip64 field of a local header holds both sizes
      var X := L.ExtraField;
      var Q := 0;
      var Found := False;
      while Q + 4 <= Length(X) do
      begin
        var Len := Integer(GetU16(X, Q + 2));
        if Q + 4 + Len > Length(X) then
          Break;
        if (GetU16(X, Q) = Zip64ExtraId) and (Len >= 16) then
        begin
          LocalUncompressed := GetU64(X, Q + 4);
          LocalCompressed := GetU64(X, Q + 12);
          Found := True;
          Break;
        end;
        Q := Q + 4 + Len;
      end;
      if not Found then
        Invalid('bad Zip64 extra field');
    end;
    if (L.CRC32 <> H.CRC32) or (LocalCompressed <> E.CompressedSize) or
        (LocalUncompressed <> E.UncompressedSize) then
      Invalid('the local header does not match the central directory');
  end
  else
  begin
    // The data descriptor after the data: an optional signature, the CRC-32 and the sizes
    var DescPos := DataStart + E.CompressedSize;
    var SizeBytes := 4;
    if E.Zip64 then
      SizeBytes := 8;
    var Available := FCentralOffset - DescPos;
    if Available > 4 + 4 + 2 * SizeBytes then
      Available := 4 + 4 + 2 * SizeBytes;
    if Available < 4 + 2 * SizeBytes then
      Invalid('the data descriptor is outside the archive');
    var D := ReadArchive(DescPos, Integer(Available));
    var R := 0;
    if (GetU32(D, 0) = DescriptorSignature) and (Available = 4 + 4 + 2 * SizeBytes) then
      R := 4;
    var Crc := GetU32(D, R);
    var Compressed: Int64;
    var Uncompressed: Int64;
    if E.Zip64 then
    begin
      Compressed := GetU64(D, R + 4);
      Uncompressed := GetU64(D, R + 12);
    end
    else
    begin
      Compressed := GetU32(D, R + 4);
      Uncompressed := GetU32(D, R + 8);
    end;
    if (Crc <> H.CRC32) or (Compressed <> E.CompressedSize) or
        (Uncompressed <> E.UncompressedSize) then
      raise EZipException.Create(
        'the data descriptor of the entry "' + E.Name +
            '" does not match the central directory'
      );
  end;

  if (H.CompressionMethod = MethodStored) and (E.CompressedSize <> E.UncompressedSize) then
    Invalid('the sizes of a stored entry differ');
  FLocalHeader := L;
  // A new stream makes the earlier ones stop
  Inc(FSource.Generation);
  var Range := TZipRangeStream.Create(FSource, DataStart, E.CompressedSize);
  var Check := Default(TZipEntryCheck);
  Check.Init(E.Name, E.UncompressedSize, H.CRC32);
  if H.CompressionMethod = MethodStored then
    Result := TZipStoredStream.Create(Range, Check)
  else
    Result := TZipInflateStream.Create(Range, Check);
end;

// Whether the name of an entry is a directory: it ends with `/`.
function IsDirectoryName(const Name: string): Boolean;
begin
  Result := Name.EndsWith('/');
end;

// The path of a file or directory under Root (which ends with a separator), with `/`.
function RelativeName(const FullName, Root: string): string;
begin
  Result := StringReplace(
    Copy(FullName, Length(Root) + 1, MaxInt),
    PathDelim,
    '/',
    [TReplaceFlag.rfReplaceAll]
  );
end;

// Whether two expanded paths name the same file as the target compares names (Windows ignores
// case).
function SameFileName(const A, B: string): Boolean;
begin
  if TOSVersion.Platform = TOSVersion.TPlatform.pfWindows then
    Result := AnsiSameText(A, B)
  else
    Result := A = B;
end;

type
  // Uses TFileStream's protected functions.
  TExtractStream = class(TFileStream)
  public
    // Creates the file Name in Scope, or cuts it to 0 bytes, with the exceptions of TFileStream.
    class function CreateIn(const Scope: IDirectoryScope; const Name: string): TStream; static;
  end;

// The directory Path held open, made if it is missing.
function OpenExtractRoot(const Path: string): IDirectoryScope;
begin
  var Dir := Path;
  if Dir = '' then
    Dir := '.';
  TDirectory.CreateDirectory(Dir);
  Result := TCheckedScope.OpenInUse(Dir, TScopeLinks.InsideOnly);
end;

class function TExtractStream.CreateIn(
  const Scope: IDirectoryScope;
  const Name: string
): TStream;
begin
  try
    Result := CreateOver(Scope.OpenFile(Name, TFileOpenMode.omCreate), Name);
  except
    on E: EInOutError do
    begin
      if E.ErrorKind = TIOErrorKind.ekPathEscapes then
        raise;
      var Failure := EFCreateError.Create(E.Message);
      Failure.ErrorKind := E.ErrorKind;
      Failure.ErrorCode := E.ErrorCode;
      raise Failure;
    end;
  end;
end;

// Why the name of an entry cannot be extracted (7), or '' when it can.
function UnsafeReason(const Name: string): string;
begin
  if Name = '' then
    Exit('the name is empty');
  if Name[1] = '/' then
    Exit('the name is an absolute path');
  if Pos(#0, Name) > 0 then
    Exit('the name contains a NUL character');
  // The `/` that ends the name of a directory is not an empty part
  var Rel := Name;
  if IsDirectoryName(Rel) then
    Rel := Copy(Rel, 1, Length(Rel) - 1);
  for var Part in Rel.Split(['/']) do
  begin
    if (Part = '') or (Part = '.') or (Part = '..') then
      Exit('the name contains an empty, "." or ".." part');
    // Refused on every target, so that an archive extracts the same everywhere
    var Odd := TCheckedScope.OddOnWindows(Part);
    if Odd <> '' then
      Exit('the name ' + Odd);
  end;
  Result := '';
end;

function CannotExtract(const Name, Reason: string): EZipException;
begin
  Result := EZipException.Create('cannot extract the entry "' + Name + '": ' + Reason);
end;

function TZipFile.ExtractPath(Index: Integer): string;
begin
  var Name := FEntries[CheckIndex(Index)].Name;
  var Reason := UnsafeReason(Name);
  if Reason <> '' then
    raise CannotExtract(Name, Reason);
  Result := Name;
  if IsDirectoryName(Result) then
    Result := Copy(Result, 1, Length(Result) - 1);
end;

procedure TZipFile.ExtractEntry(
  Index: Integer;
  const RelPath, Path: string;
  CreateSubdirs: Boolean;
  var Scope: IDirectoryScope
);
begin
  var Name := FEntries[Index].Name;
  try
    // Without the subdirectories a directory has nothing to make (as XE4)
    if IsDirectoryName(Name) then
    begin
      // An extraction stops the streams Read returned before it, even when it reads nothing
      Inc(FSource.Generation);
      if CreateSubdirs then
      begin
        if Scope = nil then
          Scope := OpenExtractRoot(Path);
        Scope.CreateDirectory(RelPath, True);
      end;
      Exit;
    end;
    // The entry is checked before its file is made
    var Source := OpenEntry(Index);
    try
      if Scope = nil then
        Scope := OpenExtractRoot(Path);
      var Target := RelPath;
      var DirEnd := LastDelimiter('/', RelPath);
      if not CreateSubdirs then
        Target := Copy(RelPath, DirEnd + 1, MaxInt)
      else if DirEnd > 0 then
        Scope.CreateDirectory(Copy(RelPath, 1, DirEnd - 1), True);
      var Dest := TExtractStream.CreateIn(Scope, Target);
      try
        var Buffer: TBytes;
        SetLength(Buffer, ChunkSize);
        repeat
          var N := Source.Read(Buffer, 0, ChunkSize);
          if N > 0 then
            Dest.WriteBuffer(Buffer, 0, N);
        until N = 0;
      finally
        Dest.Close;
      end;
    finally
      Source.Close;
    end;
  except
    // A link in Path that leads out of it is refused as a name that does
    on E: EInOutError do
    begin
      if E.ErrorKind <> TIOErrorKind.ekPathEscapes then
        raise;
      var Failure := CannotExtract(Name, TCheckedScope.EscapeReason(E));
      Failure.ErrorKind := E.ErrorKind;
      raise Failure;
    end;
  end;
end;

procedure TZipFile.Extract(const FileName: string; const Path: string; CreateSubdirs: Boolean);
begin
  Extract(EntryIndex(FileName), Path, CreateSubdirs);
end;

procedure TZipFile.Extract(Index: Integer; const Path: string; CreateSubdirs: Boolean);
begin
  var Scope: IDirectoryScope := nil;
  try
    ExtractEntry(Index, ExtractPath(Index), Path, CreateSubdirs, Scope);
  finally
    if Scope <> nil then
      Scope.Close;
  end;
end;

procedure TZipFile.ExtractAll(const Path: string);
begin
  CheckReadable;
  var Paths: TArray<string>;
  SetLength(Paths, Length(FEntries));
  for var I := 0 to High(FEntries) do
    Paths[I] := ExtractPath(I);
  var Scope: IDirectoryScope := nil;
  try
    for var I := 0 to High(FEntries) do
      ExtractEntry(I, Paths[I], Path, True, Scope);
  finally
    if Scope <> nil then
      Scope.Close;
  end;
end;

class procedure TZipFile.ExtractZipFile(const ZipFileName: string; const Path: string);
begin
  var Zip := TZipFile.Create;
  try
    Zip.Open(ZipFileName, TZipMode.zmRead);
    Zip.ExtractAll(Path);
  finally
    Zip.Free;
  end;
end;

class procedure TZipFile.ZipDirectoryContents(
  const ZipFileName: string;
  const Path: string;
  Compression: TZipCompression
);
begin
  // Checked before the archive is made (an archive of empty directories adds no file)
  var Method := Cardinal(Ord(Compression));
  if (Method <> MethodStored) and (Method <> MethodDeflate) then
    raise EZipException.Create('unsupported compression method ' + IntToStr(Method));
  // The files are listed before the archive is made; an archive already there is not one of
  // them (it is made again)
  var Files := TDirectory.GetFiles(Path, '*', TSearchOption.soAllDirectories);
  var Dirs := TDirectory.GetDirectories(Path, '*', TSearchOption.soAllDirectories);
  var Archive := ExpandFileName(ZipFileName);
  var Root := IncludeTrailingPathDelimiter(Path);
  var Names: TArray<string>;
  var Count := 0;
  SetLength(Names, Length(Files) + Length(Dirs));
  for var F in Files do
    if not SameFileName(ExpandFileName(F), Archive) then
    begin
      Names[Count] := RelativeName(F, Root);
      Inc(Count);
    end;
  for var D in Dirs do
  begin
    Names[Count] := RelativeName(D, Root) + '/';
    Inc(Count);
  end;
  SetLength(Names, Count);
  TArray.Sort<string>(Names);
  // A directory is an entry of its own only when it is empty (once the archive is left out):
  // then the name after it in this order does not start with it
  Count := 0;
  for var I := 0 to High(Names) do
    if not IsDirectoryName(Names[I]) or (I = High(Names)) or
        not Names[I + 1].StartsWith(Names[I]) then
    begin
      Names[Count] := Names[I];
      Inc(Count);
    end;
  SetLength(Names, Count);
  var Zip := TZipFile.Create;
  try
    Zip.Open(ZipFileName, TZipMode.zmWrite);
    for var Name in Names do
    begin
      var Source := Root + StringReplace(Name, '/', PathDelim, [TReplaceFlag.rfReplaceAll]);
      if IsDirectoryName(Name) then
        Zip.AddEntry(
          TBytesStream.Create,
          Name,
          TZipCompression.zcStored,
          DateTimeToDos(TFile.GetLastWriteTime(ExcludeTrailingPathDelimiter(Source)))
        )
      else
        Zip.Add(Source, Name, Compression);
    end;
  finally
    Zip.Free;
  end;
end;

procedure TZipFile.Read(const FileName: string; out Bytes: TBytes);
begin
  Read(EntryIndex(FileName), Bytes);
end;

procedure TZipFile.Read(Index: Integer; out Bytes: TBytes);
begin
  Bytes := nil;
  // Checked before the entry is opened, which stops the streams Read returned earlier
  var Size := FEntries[CheckIndex(Index)].UncompressedSize;
  if Size > MaxInt then
    raise EZipException.Create(
      'the entry "' + FEntries[Index].Name +
          '" is too large to read into TBytes'
    );
  var Stream := OpenEntry(Index);
  var Data: TBytes;
  SetLength(Data, Integer(Size));
  // The streams check the entry when they reach its size (an empty entry at the first read)
  var Done := 0;
  repeat
    var N := Stream.Read(Data, Done, Length(Data) - Done);
    Inc(Done, N);
  until (N = 0) or (Done = Length(Data));
  Stream.Close;
  Bytes := Data;
end;

procedure TZipFile.Read(const FileName: string; out Stream: TStream; out LocalHeader: TZipHeader);
begin
  Read(EntryIndex(FileName), Stream, LocalHeader);
end;

procedure TZipFile.Read(Index: Integer; out Stream: TStream; out LocalHeader: TZipHeader);
begin
  Stream := nil;
  Stream := OpenEntry(Index);
  LocalHeader := FLocalHeader;
end;

function TZipFile.IndexOf(const FileName: string): Integer;
begin
  CheckOpen;
  for var I := 0 to High(FEntries) do
    if SameText(FEntries[I].Name, FileName) then
      Exit(I);
  Result := -1;
end;

function TZipFile.GetFileCount: Integer;
begin
  CheckOpen;
  Result := Length(FEntries);
end;

function TZipFile.GetFileNames: TArray<string>;
begin
  CheckOpen;
  SetLength(Result, Length(FEntries));
  for var I := 0 to High(FEntries) do
    Result[I] := FEntries[I].Name;
end;

function TZipFile.GetFileInfos: TArray<TZipHeader>;
begin
  CheckOpen;
  SetLength(Result, Length(FEntries));
  for var I := 0 to High(FEntries) do
    Result[I] := FEntries[I].Header;
end;

function TZipFile.GetFileInfo(Index: Integer): TZipHeader;
begin
  Result := FEntries[CheckEntryIndex(Index)].Header;
end;

function TZipFile.GetFileComment(Index: Integer): string;
begin
  Result := FEntries[CheckEntryIndex(Index)].Comment;
end;

procedure TZipFile.SetFileComment(Index: Integer; const Value: string);
begin
  CheckWritable;
  CheckEntryIndex(Index);
  var Bytes := EncodeText(Value, 'the comment of an entry');
  // An entry read without bit 11 takes it for a comment that is not ASCII when its name reads
  // the same as UTF-8 (a name in code page 437 would read otherwise)
  var Flag := FEntries[Index].Header.Flag;
  if ((Flag and FlagUtf8) = 0) and not IsAscii(Value) then
  begin
    try
      TEncoding.UTF8Strict.GetString(FEntries[Index].Header.FileName);
    except
      on EEncodingError do
        raise EZipException.Create(
          'the comment of the entry "' + FEntries[Index].Name +
              '" cannot be written as UTF-8: its name is not UTF-8'
        );
    end;
    FEntries[Index].Header.Flag := Flag or FlagUtf8;
  end;
  FEntries[Index].Comment := Value;
  FEntries[Index].Header.FileComment := Bytes;
  FEntries[Index].Header.FileCommentLength := Length(Bytes);
end;

procedure TZipFile.SetUTF8Support(Value: Boolean);
begin
  CheckWritable;
  if Length(FEntries) > 0 then
    raise EZipException.Create('UTF8Support can only be changed before any entry');
  FUTF8Support := Value;
end;

function TZipFile.GetComment: string;
begin
  CheckOpen;
  Result := FComment;
end;

procedure TZipFile.SetComment(const Value: string);
begin
  CheckWritable;
  FCommentBytes := EncodeText(Value, 'the comment of the archive');
  FComment := Value;
end;

procedure TZipFile.SetMaxTotalSize(const Value: Int64);
begin
  if Value <= 0 then
    raise EArgumentOutOfRangeException.Create('MaxTotalSize must be positive');
  FMaxTotalSize := Value;
end;

procedure TZipFile.SetMaxFileCount(Value: Integer);
begin
  if Value <= 0 then
    raise EArgumentOutOfRangeException.Create('MaxFileCount must be positive');
  FMaxFileCount := Value;
end;

end.
