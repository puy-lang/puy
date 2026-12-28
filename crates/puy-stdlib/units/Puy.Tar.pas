unit Puy.Tar;

// tar archives (docs/spec/stdlib/Puy.Tar/README.md), written from the published format (POSIX
// pax and ustar) and read in order: TTarReader goes from entry to entry of a stream that need
// not seek, TTarWriter writes one entry after the other. Neither holds the content of an entry.

interface

uses
  System.Classes,
  System.Generics.Collections,
  System.SysUtils;

type
  /// What is wrong with an archive, or with what was asked of it. ErrorKind is ekPathEscapes when
  /// an entry was refused because a link is on its way, or because an installed file system takes
  /// its name out of the directory, and ekNone otherwise.
  ETarError = class(Exception)
  private
    FErrorKind: TIOErrorKind;
  public
    property ErrorKind: TIOErrorKind read FErrorKind write FErrorKind;
  end;

  // Other is an entry of a type this unit does not know: its content can be read.
  TTarEntryKind = (
    RegularFile,
    Directory,
    SymLink,
    HardLink,
    CharDevice,
    BlockDevice,
    Fifo,
    Other
  );

  TTarEntry = record
    Kind: TTarEntryKind;
    // As in the archive, with `/`, but without the `/` at the end of a directory's
    Name: string;
    // The bytes of the content; 0 but for RegularFile and Other
    Size: Int64;
    // What a SymLink points to, or the Name of the entry a HardLink is the same file as
    LinkTarget: string;
    Permissions: TFilePermissions;
    Modified: TInstant;
    UserId: Int64;
    GroupId: Int64;
    UserName: string;
    GroupName: string;
    // Of CharDevice and BlockDevice
    DeviceMajor: Cardinal;
    DeviceMinor: Cardinal;
    // Whether Name or LinkTarget has U+FFFD for bytes that are not UTF-8: not a path to use
    IsLossy: Boolean;
    // The bytes of Name and LinkTarget in the archive
    NameBytes: TBytes;
    LinkTargetBytes: TBytes;
  end;

  TTarExtractOption = (
    // The permissions as written: without it, no set-user-ID, set-group-ID and sticky bits,
    // and nothing that others than the owner may write
    AllPermissions,
    // The user and the group, by number
    Owner,
    // A hard link becomes a file of its own with the same content. Without it, the two names are
    // one file, as in the archive: writing to one changes the other
    CopyHardLinks
  );
  TTarExtractOptions = set of TTarExtractOption;

  // Called before an entry is extracted: False leaves it out, and what it changes in Entry
  // (but for Kind and Size) is what is extracted.
  TTarFilter = reference to function(var Entry: TTarEntry): Boolean;

  TTarReader = class(TRefObject)
  private
    type
      // The archive's stream and where the reader is in it, shared with the Content streams
      TSource = class(TRefObject)
      public
        Stream: TStream;
        Buffer: TBytes;
        // The bytes of Buffer not taken yet
        First: Integer;
        Last: Integer;
        // The content of the current entry not read yet, and the padding after it
        Left: Int64;
        Padding: Integer;
        // Counts the entries: a Content stream reads only while its own is the current one
        Generation: Int64;
        // Set while reading: still set later, it failed on the way
        Broken: Boolean;
        constructor Create(AStream: TStream);
        function Take(var Dest: TBytes; Offset, Count: Integer): Integer;
        procedure TakeAll(var Dest: TBytes; Count: Integer);
        procedure Skip(Count: Int64);
        procedure CheckUsable;
        procedure Drain;
      end;

      // The records of the extended headers in force for an entry
      TExtended = record
        HasPath: Boolean;
        Path: TBytes;
        HasLinkPath: Boolean;
        LinkPath: TBytes;
        HasUserName: Boolean;
        UserName: TBytes;
        HasGroupName: Boolean;
        GroupName: TBytes;
        HasSize: Boolean;
        Size: Int64;
        HasUserId: Boolean;
        UserId: Int64;
        HasGroupId: Boolean;
        GroupId: Int64;
        HasModified: Boolean;
        Modified: TInstant;
        procedure Read(const Data: TBytes);
        procedure Put(const Key: string; const Value: TBytes);
      end;
  private
    FSource: TSource;
    FHeader: TBytes;
    FGlobal: TExtended;
    FEntry: TTarEntry;
    FContent: TStream;
    FDone: Boolean;
    FCount: Int64;
    FTotal: Int64;
    FMaxTotalSize: Int64;
    FMaxEntryCount: Int64;
    function ReadHeader: Boolean;
    function ReadMetadata(const Size: Int64): TBytes;
    procedure CountEntry;
    procedure SetEntry(const Extended: TExtended; const LongName, LongLink: TBytes);
    procedure CountContent(const Size: Int64);
    function GetContent: TStream;
    procedure SetMaxTotalSize(const Value: Int64);
    procedure SetMaxEntryCount(const Value: Int64);
  public
    // Reads the archive from the position of Source, which stays the caller's. A compressed
    // archive goes through its own stream: TZDecompressionStream.Create(Source, 31) for gzip.
    constructor Create(Source: TStream);
    // Goes to the next entry, past what is left of this one; False at the end of the archive.
    function Next: Boolean;
    // Extracts the entries after the current one below the directory Path, which is made if
    // missing. Nothing is written outside of it: ETarError for a name that leads there, and for
    // one that goes through a symbolic link.
    procedure ExtractAll(
      const Path: string;
      Options: TTarExtractOptions = [];
      const Filter: TTarFilter = nil
    );
    // The entry Next went to
    property Entry: TTarEntry read FEntry;
    // The content of Entry, read once and forward; no longer valid after Next
    property Content: TStream read GetContent;
    // The limits of the content of all the entries and of their number; 0 is no limit
    property MaxTotalSize: Int64 read FMaxTotalSize write SetMaxTotalSize;
    property MaxEntryCount: Int64 read FMaxEntryCount write SetMaxEntryCount;
  end;

  TTarWriter = class(TRefObject)
  private
    FDest: TStream;
    FClosed: Boolean;
    // Set while writing an entry: still set later, the archive ends in the middle of it
    FBroken: Boolean;
    procedure CheckOpen;
    procedure AddPath(
      const FileName, ArchiveFileName: string;
      Links: TDictionary<string, string>
    );
    procedure AddContents(
      const Path, ArchivePath: string;
      Links: TDictionary<string, string>
    );
  public
    // Writes the archive from the position of Dest, which stays the caller's.
    constructor Create(Dest: TStream);
    // Closes the archive.
    destructor Destroy; override;
    // Adds a file, a directory (without what is in it) or a symbolic link itself, under the last
    // part of its name when ArchiveFileName is ''.
    procedure Add(const FileName: string; const ArchiveFileName: string = ''); overload;
    procedure Add(Data: TBytes; const ArchiveFileName: string); overload;
    // From the position of Data, which must know its size, to its end.
    procedure Add(Data: TStream; const ArchiveFileName: string); overload;
    // Adds Entry as it is, with Entry.Size bytes of Data for a RegularFile.
    procedure AddEntry(const Entry: TTarEntry; Data: TStream = nil);
    // Adds all that is below the directory Path, with names below ArchivePath.
    procedure AddDirectoryContents(const Path: string; const ArchivePath: string = '');
    // Writes the end of the archive. Dest stays open.
    procedure Close;
  end;

implementation

uses
  Puy.Bytes,
  Puy.Paths,
  System.Generics.Defaults,
  System.IOUtils;

const
  BlockSize = 512;
  ChunkSize = 64 * 1024;
  // The limit of one extended header or long name, which is read into memory
  MaxMetadataSize = 1024 * 1024;
  NanosPerSecond = 1000000000;
  // The largest numbers in 7 and 11 octal digits
  MaxOctal7 = 2097151;
  MaxOctal11 = 8589934591;
  // Permissions as numbers: 644, 755, 777 in octal
  FileMode = 420;
  DirectoryMode = 493;
  LinkMode = 511;

  // The fields of a header: where they start and their bytes
  NameAt = 0;
  NameSize = 100;
  ModeAt = 100;
  UserIdAt = 108;
  GroupIdAt = 116;
  SizeAt = 124;
  ModifiedAt = 136;
  ChecksumAt = 148;
  ChecksumSize = 8;
  TypeAt = 156;
  LinkAt = 157;
  MagicAt = 257;
  UserNameAt = 265;
  GroupNameAt = 297;
  OwnerNameSize = 32;
  MajorAt = 329;
  MinorAt = 337;
  PrefixAt = 345;
  PrefixSize = 155;
  // Of the numbers of 7 and 11 digits, with the byte that ends them
  ShortNumber = 8;
  LongNumber = 12;

type
  // The content of an entry, forward only
  TTarContentStream = class(TStream)
  private
    FSource: TTarReader.TSource;
    FGeneration: Int64;
    FPosition: Int64;
  protected
    function GetCanSeek: Boolean; override;
  public
    constructor Create(Source: TTarReader.TSource);
    function Read(var Buffer: TBytes; Offset, Count: Integer): Integer; overload; override;
    function Write(const Buffer: TBytes; Offset, Count: Integer): Integer; overload; override;
    function Seek(const Offset: Int64; Origin: TSeekOrigin): Int64; override;
  end;

  // What is done to a directory once all that goes into it is there
  TPendingDirectory = record
    // Clean ('' for the root), and as in the entry
    Name: string;
    EntryName: string;
    Permissions: TFilePermissions;
    UserId: Int64;
    GroupId: Int64;
    Modified: TInstant;
  end;

  TTarExtractor = class
  private
    FRoot: string;
    // The directory FRoot, opened for the first entry: no name goes through a link, and none that
    // another program puts there meanwhile either
    FScope: TDirectoryScope;
    FOptions: TTarExtractOptions;
    FHasPermissions: Boolean;
    FSetsTimes: Boolean;
    FOnWindows: Boolean;
    // The directories in FScope known to be ones and not links, by their names with `/` ('' is
    // FScope itself), with their places in FPending, or -1
    FDirectories: TDictionary<string, Integer>;
    FPending: TList<TPendingDirectory>;
    // The files made here, by their clean names: only they are linked to, as one there before may
    // be a file outside too. nil when hard links are copied
    FMade: TDictionary<string, Boolean>;
    FEntryName: string;
    procedure OpenRoot(IsEntry: Boolean);
    procedure Fail(const Reason: string; Kind: TIOErrorKind = TIOErrorKind.ekNone);
    function CleanName(const Name, What: string): string;
    function IsThere(const Name: string; out Info: TFileSystemInfo): Boolean;
    procedure FailOut(const E: EInOutError);
    procedure WalkParents(const Name: string; Maker: TTarReader);
    function Allowed(const Permissions: TFilePermissions): TFilePermissions;
    procedure MakeWay(const Target: string);
    function CreateFile(const Target: string; const Permissions: TFilePermissions): TStream;
    function ReplaceFile(const Target: string; const Permissions: TFilePermissions): TStream;
    procedure SetModified(const Target: string; const Modified: TInstant);
    procedure WriteFile(
      const Target: string;
      Content: TStream;
      const Permissions: TFilePermissions;
      const UserId, GroupId: Int64;
      const Modified: TInstant
    );
    procedure MakeDirectory(const Name: string; const Entry: TTarEntry);
    procedure MakeSymLink(
      const Target, LinkTarget: string;
      const UserId, GroupId: Int64
    );
    function LinkTo(const Name, Linked: string): Boolean;
    function PutLink(
      const Name, Linked: string;
      const Info: TFileSystemInfo
    ): Boolean;
    procedure CopyFile(
      const Name, Linked: string;
      const Entry: TTarEntry;
      const Info: TFileSystemInfo;
      Reader: TTarReader
    );
    procedure MakeLinked(const Name: string; const Entry: TTarEntry; Reader: TTarReader);
    procedure ExtractChecked(const Name: string; const Entry: TTarEntry; Reader: TTarReader);
    procedure FinishDirectory(const D: TPendingDirectory);
  public
    constructor Create(const Path: string; Options: TTarExtractOptions);
    destructor Destroy; override;
    procedure Extract(const Entry: TTarEntry; Reader: TTarReader);
    // Gives the directories their permissions, owners and times.
    procedure Finish;
  end;

procedure Invalid(const What: string);
begin
  raise ETarError.Create('invalid tar archive: ' + What);
end;

// The text of Bytes, with U+FFFD for what is not UTF-8, which sets Lossy.
function DecodeText(const Bytes: TBytes; var Lossy: Boolean): string;
begin
  try
    Result := TEncoding.UTF8Strict.GetString(Bytes);
  except
    on EEncodingError do
    begin
      Lossy := True;
      Result := TEncoding.UTF8.GetString(Bytes);
    end;
  end;
end;

// The bytes of a text field of a header: up to a NUL, or all of it.
function FieldBytes(const Header: TBytes; Offset, Count: Integer): TBytes;
begin
  var Stop := BytesIndexOf(Header, 0, Offset, Count);
  if Stop >= 0 then
    Count := Stop - Offset;
  SetLength(Result, Count);
  BytesCopy(Result, 0, Header, Offset, Count);
end;

// A number field of a header: octal digits, or with the first bit set a big-endian number in
// two's complement (the extension of GNU for what does not fit).
function FieldNumber(const Header: TBytes; Offset, Count: Integer): Int64;
begin
  Result := 0;
  var I := Offset;
  var Stop := Offset + Count;
  if Header[I] >= $80 then
  begin
    // The bit after the mark is the sign
    if (Header[I] and $40) <> 0 then
      Result := -1;
    Result := Result * 64 + (Header[I] and $3F);
    Inc(I);
    while I < Stop do
    begin
      if (Result > High(Int64) div 256) or (Result < Low(Int64) div 256) then
        Invalid('a number in a header is out of range');
      Result := Result * 256 + Header[I];
      Inc(I);
    end;
    Exit;
  end;
  while (I < Stop) and (Header[I] = Ord(' ')) do
    Inc(I);
  while (I < Stop) and (Header[I] >= Ord('0')) and (Header[I] <= Ord('7')) do
  begin
    Result := Result * 8 + (Header[I] - Ord('0'));
    Inc(I);
  end;
  if (I < Stop) and (Header[I] <> 0) and (Header[I] <> Ord(' ')) then
    Invalid('bad number in a header');
end;

// The sum of the bytes of a header with its checksum field read as spaces.
function HeaderSum(const Header: TBytes): Integer;
begin
  Result := ChecksumSize * Ord(' ');
  for var I := 0 to ChecksumAt - 1 do
    Inc(Result, Header[I]);
  for var I := ChecksumAt + ChecksumSize to BlockSize - 1 do
    Inc(Result, Header[I]);
end;

// The same sum of the bytes as signed numbers, which some old programs wrote.
function SignedHeaderSum(const Header: TBytes): Integer;
begin
  Result := HeaderSum(Header);
  for var I := 0 to BlockSize - 1 do
    if (Header[I] >= $80) and ((I < ChecksumAt) or (I >= ChecksumAt + ChecksumSize)) then
      Dec(Result, 256);
end;

function PermissionsOf(Mode: Int64): TFilePermissions;
begin
  Result := [];
  for var P := Low(TFilePermission) to High(TFilePermission) do
    if ((Mode shr Ord(P)) and 1) <> 0 then
      Include(Result, P);
end;

function ModeOf(const Permissions: TFilePermissions): Integer;
begin
  Result := 0;
  for var P in Permissions do
    Result := Result or (1 shl Ord(P));
end;

// Seconds and Nanos (0..999999999) after them as an instant, at the ends of its range when out
// of it.
function InstantOf(const Seconds: Int64; Nanos: Integer): TInstant;
begin
  if Seconds >= High(Int64) div NanosPerSecond then
    Exit(TInstant.FromUnixNanos(High(Int64)));
  if Seconds <= Low(Int64) div NanosPerSecond then
    Exit(TInstant.FromUnixNanos(Low(Int64)));
  Result := TInstant.FromUnixNanos(Seconds * NanosPerSecond + Nanos);
end;

// The whole number S of a record, with a `-` when Signed.
function RecordNumber(const Key, S: string; Signed: Boolean): Int64;
begin
  var Digits := S;
  if Signed and Digits.StartsWith('-') then
    Digits := Copy(Digits, 2, MaxInt);
  var Good := Digits <> '';
  for var C in Digits do
    if (C < '0') or (C > '9') then
      Good := False;
  Result := 0;
  if not Good or not TryStrToInt64(S, Result) then
    Invalid('bad value of "' + Key + '" in an extended header');
end;

// The time S of a record: seconds with a fraction, kept to the nanosecond.
function RecordTime(const Key, S: string): TInstant;
begin
  var Whole := S;
  var Fraction := '';
  var Dot := Pos('.', S);
  if Dot > 0 then
  begin
    Whole := Copy(S, 1, Dot - 1);
    Fraction := Copy(S, Dot + 1, MaxInt);
  end;
  var Seconds := RecordNumber(Key, Whole, True);
  var Nanos := 0;
  if Fraction <> '' then
  begin
    for var C in Fraction do
      if (C < '0') or (C > '9') then
        Invalid('bad value of "' + Key + '" in an extended header');
    Nanos := StrToInt(Copy(Fraction + '000000000', 1, 9));
  end;
  // -1.25 is 0.75 after -2
  if Whole.StartsWith('-') and (Nanos > 0) and (Seconds > Low(Int64)) then
  begin
    Dec(Seconds);
    Nanos := NanosPerSecond - Nanos;
  end;
  Result := InstantOf(Seconds, Nanos);
end;

{ TTarReader.TSource }

constructor TTarReader.TSource.Create(AStream: TStream);
begin
  inherited Create;
  Stream := AStream;
  SetLength(Buffer, ChunkSize);
end;

// Reads up to Count bytes of the archive; 0 only at its end.
function TTarReader.TSource.Take(var Dest: TBytes; Offset, Count: Integer): Integer;
begin
  if First = Last then
  begin
    // A large read needs no copy through the buffer
    if Count >= Length(Buffer) then
      Exit(Stream.Read(Dest, Offset, Count));
    First := 0;
    Last := 0;
    Last := Stream.Read(Buffer, 0, Length(Buffer));
  end;
  Result := Last - First;
  if Result > Count then
    Result := Count;
  BytesCopy(Dest, Offset, Buffer, First, Result);
  Inc(First, Result);
end;

procedure TTarReader.TSource.TakeAll(var Dest: TBytes; Count: Integer);
begin
  var Got := 0;
  while Got < Count do
  begin
    var N := Take(Dest, Got, Count - Got);
    if N = 0 then
      Invalid('unexpected end of the archive');
    Inc(Got, N);
  end;
end;

procedure TTarReader.TSource.Skip(Count: Int64);
begin
  var Buffered := Last - First;
  if Count <= Buffered then
  begin
    Inc(First, Integer(Count));
    Exit;
  end;
  Dec(Count, Buffered);
  First := 0;
  Last := 0;
  if Stream.CanSeek then
  begin
    // A seek past the end is no error of the stream
    if Count > Stream.Size - Stream.Position then
      Invalid('unexpected end of the archive');
    Stream.Seek(Count, TSeekOrigin.soCurrent);
    Exit;
  end;
  while Count > 0 do
  begin
    var N := Stream.Read(Buffer, 0, Length(Buffer));
    if N = 0 then
      Invalid('unexpected end of the archive');
    if N > Count then
    begin
      First := Integer(Count);
      Last := N;
      Exit;
    end;
    Dec(Count, N);
  end;
end;

procedure TTarReader.TSource.CheckUsable;
begin
  if Broken then
    raise ETarError.Create('the archive cannot be read on after an error');
end;

// Reads on to the end of a stream that cannot seek: a decompression stream checks its data
// there, and a process that writes to a pipe is not cut off.
procedure TTarReader.TSource.Drain;
begin
  First := 0;
  Last := 0;
  if Stream.CanSeek then
    Exit;
  repeat
    var N := Stream.Read(Buffer, 0, Length(Buffer));
  until N = 0;
end;

{ TTarContentStream }

constructor TTarContentStream.Create(Source: TTarReader.TSource);
begin
  inherited Create;
  FSource := Source;
  FGeneration := Source.Generation;
end;

function TTarContentStream.GetCanSeek: Boolean;
begin
  Result := False;
end;

function TTarContentStream.Read(var Buffer: TBytes; Offset, Count: Integer): Integer;
begin
  CheckBufferRange(Buffer, Offset, Count);
  if FSource.Generation <> FGeneration then
    raise ETarError.Create('the content is no longer valid: the reader went to another entry');
  FSource.CheckUsable;
  if Count > FSource.Left then
    Count := Integer(FSource.Left);
  if Count = 0 then
    Exit(0);
  FSource.Broken := True;
  Result := FSource.Take(Buffer, Offset, Count);
  if Result = 0 then
    Invalid('unexpected end of the archive');
  FSource.Broken := False;
  Dec(FSource.Left, Result);
  Inc(FPosition, Result);
end;

function TTarContentStream.Write(const Buffer: TBytes; Offset, Count: Integer): Integer;
begin
  raise EStreamError.Create('the content of an entry is read-only');
end;

function TTarContentStream.Seek(const Offset: Int64; Origin: TSeekOrigin): Int64;
begin
  var Target: Int64 := -1;
  case Origin of
    TSeekOrigin.soBeginning: Target := Offset;
    TSeekOrigin.soCurrent: Target := FPosition + Offset;
  end;
  if Target < FPosition then
    raise EStreamError.Create('the content of an entry can only seek forward');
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

{ TTarReader.TExtended }

// Reads the records `length key=value` and a line feed, where the length counts all of it.
procedure TTarReader.TExtended.Read(const Data: TBytes);
begin
  var At := 0;
  while At < Length(Data) do
  begin
    var Size := 0;
    var P := At;
    while (P < Length(Data)) and (Data[P] >= Ord('0')) and (Data[P] <= Ord('9')) and
        (Size <= MaxMetadataSize) do
    begin
      Size := Size * 10 + (Data[P] - Ord('0'));
      Inc(P);
    end;
    var Stop := At + Size - 1;
    if (P = At) or (P >= Length(Data)) or (Data[P] <> Ord(' ')) or (Stop <= P) or
        (Stop >= Length(Data)) or (Data[Stop] <> 10) then
      Invalid('bad record in an extended header');
    Inc(P);
    var Equals := BytesIndexOf(Data, Ord('='), P, Stop - P);
    if Equals <= P then
      Invalid('bad record in an extended header');
    Put(
      TEncoding.UTF8.GetString(Data, P, Equals - P),
      Copy(Data, Equals + 1, Stop - Equals - 1)
    );
    At := Stop + 1;
  end;
end;

// Takes one record; an empty value takes back what an earlier header said.
procedure TTarReader.TExtended.Put(const Key: string; const Value: TBytes);
begin
  var Has := Length(Value) > 0;
  var Lossy := False;
  if (Key = 'path') or (Key = 'linkpath') then
    if BytesIndexOf(Value, 0) >= 0 then
      Invalid('a NUL character in the value of "' + Key + '"');
  if Key = 'path' then
  begin
    HasPath := Has;
    Path := Value;
  end
  else if Key = 'linkpath' then
  begin
    HasLinkPath := Has;
    LinkPath := Value;
  end
  else if Key = 'uname' then
  begin
    HasUserName := Has;
    UserName := Value;
  end
  else if Key = 'gname' then
  begin
    HasGroupName := Has;
    GroupName := Value;
  end
  else if Key = 'size' then
  begin
    HasSize := Has;
    if Has then
      Size := RecordNumber(Key, DecodeText(Value, Lossy), False);
  end
  else if Key = 'uid' then
  begin
    HasUserId := Has;
    if Has then
      UserId := RecordNumber(Key, DecodeText(Value, Lossy), True);
  end
  else if Key = 'gid' then
  begin
    HasGroupId := Has;
    if Has then
      GroupId := RecordNumber(Key, DecodeText(Value, Lossy), True);
  end
  else if Key = 'mtime' then
  begin
    HasModified := Has;
    if Has then
      Modified := RecordTime(Key, DecodeText(Value, Lossy));
  end
  else if Key.StartsWith('GNU.sparse.') then
    raise ETarError.Create('sparse files in a tar archive are not supported');
end;

{ TTarReader }

constructor TTarReader.Create(Source: TStream);
begin
  inherited Create;
  if Source = nil then
    raise EArgumentNilException.Create('Source is nil');
  FSource := TSource.Create(Source);
  SetLength(FHeader, BlockSize);
end;

// Reads the next header into FHeader; False at the end of the archive: two blocks of zeros, or
// the end of the stream where a header would start.
function TTarReader.ReadHeader: Boolean;
begin
  for var Zeros := 0 to 1 do
  begin
    var Got := FSource.Take(FHeader, 0, BlockSize);
    if Got = 0 then
      Exit(False);
    while Got < BlockSize do
    begin
      var N := FSource.Take(FHeader, Got, BlockSize - Got);
      if N = 0 then
        Invalid('unexpected end of the archive');
      Inc(Got, N);
    end;
    // The sum of a block of zeros, which no header has: one has a name and digits
    var Sum := HeaderSum(FHeader);
    if (Sum <> ChecksumSize * Ord(' ')) or (FHeader[ChecksumAt] <> 0) then
    begin
      if Zeros > 0 then
        Invalid('a single block of zeros between entries');
      var Written: Int64 := -1;
      try
        Written := FieldNumber(FHeader, ChecksumAt, ChecksumSize);
      except
        // No number at all: what is read is no archive, and that is what to say
        on ETarError do
          Written := -1;
      end;
      if (Written <> Sum) and (Written <> SignedHeaderSum(FHeader)) then
        Invalid('bad header checksum');
      Exit(True);
    end;
  end;
  Result := False;
end;

// The content of an extended header or a long name, with its padding taken too.
function TTarReader.ReadMetadata(const Size: Int64): TBytes;
begin
  if Size > MaxMetadataSize then
    Invalid('an extended header is larger than ' + IntToStr(MaxMetadataSize) + ' bytes');
  SetLength(Result, Size);
  FSource.TakeAll(Result, Integer(Size));
  FSource.Skip((BlockSize - Size mod BlockSize) mod BlockSize);
end;

// Counts an entry, or a directory made only for the way to one, against the limit.
procedure TTarReader.CountEntry;
begin
  Inc(FCount);
  if (FMaxEntryCount > 0) and (FCount > FMaxEntryCount) then
    raise ETarError.Create(
      'the archive exceeds the limit of ' + IntToStr(FMaxEntryCount) + ' entries'
    );
end;

// Adds Size to the content of the archive, against its limit.
procedure TTarReader.CountContent(const Size: Int64);
begin
  if (FMaxTotalSize > 0) and (Size > FMaxTotalSize - FTotal) then
    raise ETarError.Create(
      'the archive exceeds the size limit of ' + IntToStr(FMaxTotalSize) + ' bytes'
    );
  // Without a limit, a total past Int64 only stays there
  if Size > High(Int64) - FTotal then
    FTotal := High(Int64)
  else
    Inc(FTotal, Size);
end;

// Makes the entry of FHeader the current one.
procedure TTarReader.SetEntry(const Extended: TExtended; const LongName, LongLink: TBytes);
begin
  var E := Default(TTarEntry);
  var TypeFlag := FHeader[TypeAt];
  // `ustar` and a NUL is POSIX, with the start of a long name in its own field
  var IsUstar := (FHeader[MagicAt] = Ord('u')) and (FHeader[MagicAt + 1] = Ord('s')) and
      (FHeader[MagicAt + 2] = Ord('t')) and (FHeader[MagicAt + 3] = Ord('a')) and
      (FHeader[MagicAt + 4] = Ord('r'));
  var HasPrefix := IsUstar and (FHeader[MagicAt + 5] = 0) and (FHeader[PrefixAt] <> 0);

  if Extended.HasPath then
    E.NameBytes := Extended.Path
  else if Length(LongName) > 0 then
    E.NameBytes := LongName
  else
  begin
    E.NameBytes := FieldBytes(FHeader, NameAt, NameSize);
    if HasPrefix then
      E.NameBytes := FieldBytes(FHeader, PrefixAt, PrefixSize) + [Byte(Ord('/'))] +
          E.NameBytes;
  end;
  E.Name := DecodeText(E.NameBytes, E.IsLossy);

  case Char(TypeFlag) of
    #0, '0', '7':
      // Before ustar a directory was a file with this name
      if E.Name.EndsWith('/') then
        E.Kind := TTarEntryKind.Directory
      else
        E.Kind := TTarEntryKind.RegularFile;
    '1': E.Kind := TTarEntryKind.HardLink;
    '2': E.Kind := TTarEntryKind.SymLink;
    '3': E.Kind := TTarEntryKind.CharDevice;
    '4': E.Kind := TTarEntryKind.BlockDevice;
    '5': E.Kind := TTarEntryKind.Directory;
    '6': E.Kind := TTarEntryKind.Fifo;
    'S': raise ETarError.Create('sparse files in a tar archive are not supported');
  else
    E.Kind := TTarEntryKind.Other;
  end;
  if E.Kind = TTarEntryKind.Directory then
    while (Length(E.Name) > 1) and E.Name.EndsWith('/') do
      E.Name := Copy(E.Name, 1, Length(E.Name) - 1);

  if E.Kind in [TTarEntryKind.SymLink, TTarEntryKind.HardLink] then
  begin
    if Extended.HasLinkPath then
      E.LinkTargetBytes := Extended.LinkPath
    else if Length(LongLink) > 0 then
      E.LinkTargetBytes := LongLink
    else
      E.LinkTargetBytes := FieldBytes(FHeader, LinkAt, NameSize);
    E.LinkTarget := DecodeText(E.LinkTargetBytes, E.IsLossy);
  end;

  var Size: Int64;
  if Extended.HasSize then
    Size := Extended.Size
  else
    Size := FieldNumber(FHeader, SizeAt, LongNumber);
  if (Size < 0) or (Size > High(Int64) - BlockSize) then
    Invalid('the size of an entry is out of range');
  // No content follows the links, devices and directories, whatever their size says
  if (TypeFlag >= Ord('1')) and (TypeFlag <= Ord('6')) then
    Size := 0;
  if E.Kind in [TTarEntryKind.RegularFile, TTarEntryKind.Other] then
    E.Size := Size;

  E.Permissions := PermissionsOf(FieldNumber(FHeader, ModeAt, ShortNumber));
  if Extended.HasModified then
    E.Modified := Extended.Modified
  else
    E.Modified := InstantOf(FieldNumber(FHeader, ModifiedAt, LongNumber), 0);
  if Extended.HasUserId then
    E.UserId := Extended.UserId
  else
    E.UserId := FieldNumber(FHeader, UserIdAt, ShortNumber);
  if Extended.HasGroupId then
    E.GroupId := Extended.GroupId
  else
    E.GroupId := FieldNumber(FHeader, GroupIdAt, ShortNumber);
  // Only names and link targets are paths to keep exact
  var Lossy := False;
  if Extended.HasUserName then
    E.UserName := DecodeText(Extended.UserName, Lossy)
  else if IsUstar then
    E.UserName := DecodeText(FieldBytes(FHeader, UserNameAt, OwnerNameSize), Lossy);
  if Extended.HasGroupName then
    E.GroupName := DecodeText(Extended.GroupName, Lossy)
  else if IsUstar then
    E.GroupName := DecodeText(FieldBytes(FHeader, GroupNameAt, OwnerNameSize), Lossy);
  if E.Kind in [TTarEntryKind.CharDevice, TTarEntryKind.BlockDevice] then
  begin
    var Major := FieldNumber(FHeader, MajorAt, ShortNumber);
    var Minor := FieldNumber(FHeader, MinorAt, ShortNumber);
    if (Major < 0) or (Major > High(Cardinal)) or (Minor < 0) or (Minor > High(Cardinal)) then
      Invalid('the number of a device is out of range');
    E.DeviceMajor := Cardinal(Major);
    E.DeviceMinor := Cardinal(Minor);
  end;

  CountEntry;
  CountContent(Size);
  FSource.Left := Size;
  FSource.Padding := Integer((BlockSize - Size mod BlockSize) mod BlockSize);
  FEntry := E;
end;

function TTarReader.Next: Boolean;
begin
  if FDone then
    Exit(False);
  FSource.CheckUsable;
  FSource.Broken := True;
  Inc(FSource.Generation);
  FContent := nil;
  FEntry := Default(TTarEntry);
  FSource.Skip(FSource.Left);
  // Apart, as Left may be near High(Int64)
  FSource.Skip(FSource.Padding);
  FSource.Left := 0;
  FSource.Padding := 0;

  var Extended := FGlobal;
  var LongName: TBytes := nil;
  var LongLink: TBytes := nil;
  var HasMetadata := False;
  while True do
  begin
    if not ReadHeader then
    begin
      if HasMetadata then
        Invalid('an extended header without its entry');
      FDone := True;
      FSource.Drain;
      FSource.Broken := False;
      Exit(False);
    end;
    var TypeFlag := Char(FHeader[TypeAt]);
    if not (TypeFlag in ['x', 'g', 'L', 'K']) then
      Break;
    var Size := FieldNumber(FHeader, SizeAt, LongNumber);
    if Size < 0 then
      Invalid('the size of an entry is out of range');
    var Data := ReadMetadata(Size);
    case TypeFlag of
      'g':
      begin
        FGlobal.Read(Data);
        Extended.Read(Data);
      end;
      'x':
      begin
        Extended.Read(Data);
        HasMetadata := True;
      end;
      'L':
      begin
        LongName := FieldBytes(Data, 0, Length(Data));
        HasMetadata := True;
      end;
      'K':
      begin
        LongLink := FieldBytes(Data, 0, Length(Data));
        HasMetadata := True;
      end;
    end;
  end;
  SetEntry(Extended, LongName, LongLink);
  FSource.Broken := False;
  Result := True;
end;

function TTarReader.GetContent: TStream;
begin
  if FContent = nil then
    FContent := TTarContentStream.Create(FSource);
  Result := FContent;
end;

procedure TTarReader.SetMaxTotalSize(const Value: Int64);
begin
  if Value < 0 then
    raise EArgumentOutOfRangeException.Create('MaxTotalSize must not be negative');
  FMaxTotalSize := Value;
end;

procedure TTarReader.SetMaxEntryCount(const Value: Int64);
begin
  if Value < 0 then
    raise EArgumentOutOfRangeException.Create('MaxEntryCount must not be negative');
  FMaxEntryCount := Value;
end;

procedure TTarReader.ExtractAll(
  const Path: string;
  Options: TTarExtractOptions;
  const Filter: TTarFilter
);
begin
  var Extractor: TTarExtractor := nil;
  try
    try
      while Next do
      begin
        var E := FEntry;
        if Assigned(Filter) and not Filter(E) then
          Continue;
        E.Kind := FEntry.Kind;
        E.Size := FEntry.Size;
        if Extractor = nil then
          Extractor := TTarExtractor.Create(Path, Options);
        Extractor.Extract(E, Self);
      end;
    except
      // The directories made so far are left as they should be, as far as that works
      if Extractor <> nil then
        try
          Extractor.Finish;
        except
          on Exception do
          begin
            // The first failure is the one to tell
          end;
        end;
      raise;
    end;
    if Extractor <> nil then
      Extractor.Finish;
  finally
    Extractor.Free;
  end;
end;

{ TTarExtractor }

constructor TTarExtractor.Create(const Path: string; Options: TTarExtractOptions);
begin
  inherited Create;
  FOptions := Options;
  FSetsTimes := True;
  FOnWindows := TOSVersion.Platform = TOSVersion.TPlatform.pfWindows;
  FDirectories := TDictionary<string, Integer>.Create;
  FPending := TList<TPendingDirectory>.Create;
  if not (TTarExtractOption.CopyHardLinks in FOptions) then
    FMade := TDictionary<string, Boolean>.Create;
  FRoot := Path;
  if FRoot = '' then
    FRoot := '.';
  TDirectory.CreateDirectory(FRoot);
  FDirectories.Add('', -1);
end;

const
  // What it takes to put something into a directory
  OwnerAccess = [
    TFilePermission.fpOwnerRead,
    TFilePermission.fpOwnerWrite,
    TFilePermission.fpOwnerExecute
  ];

// Opens the directory to extract to. IsEntry: the first entry is that directory itself.
procedure TTarExtractor.OpenRoot(IsEntry: Boolean);
begin
  var Info := TFile.GetInfo(FRoot);
  var Installed := TFileSystem.Installed;
  FHasPermissions := Info.HasPermissions and
      ((Installed = nil) or Supports(Installed, IFileSystemPermissions));
  // One there before may be closed, as an extraction leaves it, and then not even its own
  // permissions can be changed from inside
  if IsEntry and FHasPermissions and not (OwnerAccess <= Info.Permissions) then
    TFile.SetPermissions(FRoot, Info.Permissions + OwnerAccess);
  FScope := TDirectoryScope.Create(FRoot, TScopeLinks.NoLinks);
end;

destructor TTarExtractor.Destroy;
begin
  FMade.Free;
  FPending.Free;
  FDirectories.Free;
  if FScope <> nil then
    FScope.Close;
  inherited;
end;

procedure TTarExtractor.Fail(const Reason: string; Kind: TIOErrorKind);
begin
  var Failure := ETarError.Create('cannot extract the entry "' + FEntryName + '": ' + Reason);
  Failure.ErrorKind := Kind;
  raise Failure;
end;

// The failure of the entry for the failure E of FScope if that is of a name that leads through a
// link: the names are checked before, so that another program put it there meanwhile.
procedure TTarExtractor.FailOut(const E: EInOutError);
begin
  if E.ErrorKind = TIOErrorKind.ekPathEscapes then
    Fail(TCheckedScope.EscapeReason(E), E.ErrorKind);
end;

// Name without its empty and `.` parts ('' for the root of the archive), or the failure of the
// entry, which calls the name What, when it leads out of the root or is no name on this target.
function TTarExtractor.CleanName(const Name, What: string): string;
begin
  if Name = '' then
    Fail(What + ' is empty');
  if Name[1] = '/' then
    Fail(What + ' is an absolute path');
  if Pos(#0, Name) > 0 then
    Fail(What + ' contains a NUL character');
  Result := '';
  for var Part in Name.Split(['/']) do
  begin
    if (Part = '') or (Part = '.') then
      Continue;
    if Part = '..' then
      Fail(What + ' contains a ".." part');
    if FOnWindows then
    begin
      var Odd := TCheckedScope.OddOnWindows(Part);
      if Odd <> '' then
        Fail(What + ' ' + Odd);
    end;
    if Result = '' then
      Result := Part
    else
      Result := Result + '/' + Part;
  end;
end;

// A clean name as one in FScope.
function InScope(const Name: string): string;
begin
  Result := Name;
  if Result = '' then
    Result := '.';
end;

// Whether there is anything at a clean name, and what: a link itself, not what it points to.
function TTarExtractor.IsThere(const Name: string; out Info: TFileSystemInfo): Boolean;
begin
  Info := Default(TFileSystemInfo);
  try
    Info := FScope.GetInfo(InScope(Name), False);
    Result := True;
  except
    on EFileNotFoundException do
      Result := False;
  end;
end;

// Checks that the directories on the way to a clean name are ones and not links. Those
// missing are made and counted by Maker; without one they are a failure.
procedure TTarExtractor.WalkParents(const Name: string; Maker: TTarReader);
begin
  var Last := LastDelimiter('/', Name);
  if (Last <= 1) or FDirectories.ContainsKey(Copy(Name, 1, Last - 1)) then
    Exit;
  var Parent := '';
  for var Part in Copy(Name, 1, Last - 1).Split(['/']) do
  begin
    if Parent = '' then
      Parent := Part
    else
      Parent := Parent + '/' + Part;
    if not FDirectories.ContainsKey(Parent) then
    begin
      var Info: TFileSystemInfo;
      if IsThere(Parent, Info) then
        case Info.Kind of
          TFileKind.fkDirectory: ;
          TFileKind.fkSymLink:
            Fail('"' + Parent + '" is a symbolic link', TIOErrorKind.ekPathEscapes);
        else
          Fail('"' + Parent + '" is not a directory');
        end
      else if Maker <> nil then
      begin
        Maker.CountEntry;
        FScope.CreateDirectory(Parent);
      end
      else
        Fail('"' + Parent + '" does not exist');
      FDirectories.Add(Parent, -1);
    end;
  end;
end;

// The permissions an entry gets: all as written, or the safe part of them.
function TTarExtractor.Allowed(const Permissions: TFilePermissions): TFilePermissions;
begin
  Result := Permissions;
  if not (TTarExtractOption.AllPermissions in FOptions) then
    Result := Result -
        [
          TFilePermission.fpSetUserId,
          TFilePermission.fpSetGroupId,
          TFilePermission.fpSticky,
          TFilePermission.fpGroupWrite,
          TFilePermission.fpOtherWrite
        ];
end;

// Deletes what is at Target, a link itself; not a directory.
procedure TTarExtractor.MakeWay(const Target: string);
begin
  if FScope.GetInfo(Target, False).Kind = TFileKind.fkDirectory then
    Fail('there is a directory of this name');
  FScope.DeleteFile(Target);
end;

// Creates the file Target, which must not be there; a link is.
function TTarExtractor.CreateFile(
  const Target: string;
  const Permissions: TFilePermissions
): TStream;
begin
  if FHasPermissions then
    Result := FScope.CreateNew(Target, Permissions)
  else
    Result := FScope.Open(Target, TFileMode.fmCreateNew);
end;

// Creates the file Target in place of the one there, never through a link.
function TTarExtractor.ReplaceFile(
  const Target: string;
  const Permissions: TFilePermissions
): TStream;
begin
  try
    Result := CreateFile(Target, Permissions);
  except
    on E: EInOutError do
    begin
      if E.ErrorKind <> TIOErrorKind.ekAlreadyExists then
        raise;
      MakeWay(Target);
      Result := CreateFile(Target, Permissions);
    end;
  end;
end;

procedure TTarExtractor.SetModified(const Target: string; const Modified: TInstant);
begin
  if FSetsTimes then
    try
      FScope.SetLastWriteInstant(Target, Modified);
    except
      // A file system without times
      on ENotSupportedException do
        FSetsTimes := False;
    end;
end;

const
  SpecialPermissions = [
    TFilePermission.fpSetUserId,
    TFilePermission.fpSetGroupId,
    TFilePermission.fpSticky
  ];

procedure TTarExtractor.WriteFile(
  const Target: string;
  Content: TStream;
  const Permissions: TFilePermissions;
  const UserId, GroupId: Int64;
  const Modified: TInstant
);
begin
  // Setting the time of a file takes the right to read it
  var AtFirst := Permissions - SpecialPermissions + [TFilePermission.fpOwnerRead];
  var Dest := ReplaceFile(Target, AtFirst);
  try
    var Buffer: TBytes;
    SetLength(Buffer, ChunkSize);
    repeat
      var N := Content.Read(Buffer, 0, ChunkSize);
      if N > 0 then
        Dest.WriteBuffer(Buffer, 0, N);
    until N = 0;
  finally
    Dest.Close;
  end;
  // The owner first: a change of it, as a write, takes the special bits away
  if TTarExtractOption.Owner in FOptions then
    FScope.SetOwner(Target, UserId, GroupId, False);
  SetModified(Target, Modified);
  if FHasPermissions and (Permissions <> AtFirst) then
    FScope.SetPermissions(Target, Permissions);
end;

procedure TTarExtractor.MakeDirectory(const Name: string; const Entry: TTarEntry);
begin
  var Target := InScope(Name);
  var Place := -1;
  if not FDirectories.TryGetValue(Name, Place) then
    Place := -1;
  if Place < 0 then
  begin
    var Info: TFileSystemInfo;
    var IsMade := IsThere(Name, Info);
    if IsMade and (Info.Kind <> TFileKind.fkDirectory) then
    begin
      MakeWay(Target);
      IsMade := False;
    end;
    if not IsMade then
      // Only for the owner until all of it is there
      if FHasPermissions then
        FScope.CreateNewDirectory(Target, OwnerAccess)
      else
        FScope.CreateDirectory(Target)
    else if FHasPermissions and not (OwnerAccess <= Info.Permissions) then
      // One there before may be closed, as an extraction leaves it
      FScope.SetPermissions(Target, Info.Permissions + OwnerAccess);
  end;
  var Pending := Default(TPendingDirectory);
  Pending.Name := Name;
  Pending.EntryName := Entry.Name;
  Pending.Permissions := Allowed(Entry.Permissions);
  Pending.UserId := Entry.UserId;
  Pending.GroupId := Entry.GroupId;
  Pending.Modified := Entry.Modified;
  if Place >= 0 then
    FPending[Place] := Pending
  else
    FDirectories.AddOrSetValue(Name, FPending.Add(Pending));
end;

procedure TTarExtractor.MakeSymLink(
  const Target, LinkTarget: string;
  const UserId, GroupId: Int64
);
begin
  if LinkTarget = '' then
    Fail('the link has no target');
  try
    FScope.CreateSymLink(Target, LinkTarget);
  except
    on E: EInOutError do
    begin
      if E.ErrorKind <> TIOErrorKind.ekAlreadyExists then
        raise;
      MakeWay(Target);
      FScope.CreateSymLink(Target, LinkTarget);
    end;
  end;
  if TTarExtractOption.Owner in FOptions then
    FScope.SetOwner(Target, UserId, GroupId, False);
end;

// Gives the file Linked the name Name too, which must be free. False if that does not work here:
// the file is copied then, and a failure that is not about links comes again.
function TTarExtractor.LinkTo(const Name, Linked: string): Boolean;
begin
  Result := False;
  try
    FScope.CreateHardLink(Name, Linked);
    Result := True;
  except
    on E: EInOutError do
      if E.ErrorKind = TIOErrorKind.ekPathEscapes then
        raise;
    on ENotSupportedException do
    begin
      // Not tried again
      FMade.Free;
      FMade := nil;
    end;
  end;
end;

// Gives the file Linked, about which Info is, the name Name in place of what is there. False as of
// LinkTo, and then nothing is changed.
function TTarExtractor.PutLink(
  const Name, Linked: string;
  const Info: TFileSystemInfo
): Boolean;
begin
  var There: TFileSystemInfo;
  if not IsThere(Name, There) then
    Exit(LinkTo(Name, Linked));
  // Two names of one file, or one in the letters of the other
  if There.HasIdentity and Info.HasIdentity and (There.Inode = Info.Inode) and
      (There.Device = Info.Device) then
    Exit(True);
  // The copy tells that it does not go away
  if There.Kind = TFileKind.fkDirectory then
    Exit(False);
  // Under another name first: where files have no identity, Name may be Linked in other letters,
  // and deleting it would delete the file
  var Held := Name + '.puy-link';
  if not LinkTo(Held, Linked) then
    Exit(False);
  try
    MakeWay(Name);
    FScope.Move(Held, Name);
  except
    try
      FScope.DeleteFile(Held);
    except
      on Exception do
      begin
        // The first failure is the one to tell
      end;
    end;
    raise;
  end;
  Result := True;
end;

// Makes the file Name of a hard link to the file Linked, about which Info is: another name of it
// if it was made here, or else a copy.
procedure TTarExtractor.CopyFile(
  const Name, Linked: string;
  const Entry: TTarEntry;
  const Info: TFileSystemInfo;
  Reader: TTarReader
);
begin
  if (FMade <> nil) and FMade.ContainsKey(Linked) and PutLink(Name, Linked, Info) then
    Exit;
  var Permissions := Allowed(Entry.Permissions);
  if Info.HasPermissions then
    Permissions := Allowed(Info.Permissions);
  var Modified := Entry.Modified;
  if Info.HasModified then
    Modified := TInstant.FromUnixNanos(Info.Modified);
  // A file that its owner may not read is opened up for the copy
  var IsClosed := FHasPermissions and not (TFilePermission.fpOwnerRead in Info.Permissions);
  if IsClosed then
    FScope.SetPermissions(Linked, Info.Permissions + [TFilePermission.fpOwnerRead]);
  try
    var Content := FScope.OpenRead(Linked);
    try
      // A copy takes the room of the file again
      Reader.CountContent(Info.Size);
      WriteFile(Name, Content, Permissions, Entry.UserId, Entry.GroupId, Modified);
    finally
      Content.Close;
    end;
  finally
    if IsClosed then
      FScope.SetPermissions(Linked, Info.Permissions);
  end;
end;

// Makes the file of a hard link.
procedure TTarExtractor.MakeLinked(
  const Name: string;
  const Entry: TTarEntry;
  Reader: TTarReader
);
begin
  if Entry.LinkTarget = '' then
    Fail('the link has no target');
  var Linked := CleanName(Entry.LinkTarget, 'the target');
  if Linked = Name then
    Fail('the link is to itself');
  WalkParents(Linked, nil);
  var Info: TFileSystemInfo;
  if not IsThere(Linked, Info) then
    Fail('there is no file "' + Entry.LinkTarget + '" to link to');
  // The file has the owner of the entry it was made from
  var Owned := Entry;
  if Info.HasOwner then
  begin
    Owned.UserId := Info.UserId;
    Owned.GroupId := Info.GroupId;
  end;
  case Info.Kind of
    TFileKind.fkSymLink:
      MakeSymLink(Name, FScope.GetSymLinkTarget(Linked), Owned.UserId, Owned.GroupId);
    TFileKind.fkFile: CopyFile(Name, Linked, Owned, Info, Reader);
  else
    Fail('"' + Entry.LinkTarget + '" is not a file to link to');
  end;
end;

procedure TTarExtractor.Extract(const Entry: TTarEntry; Reader: TTarReader);
begin
  FEntryName := Entry.Name;
  if Entry.IsLossy then
    Fail('the name or the target of the link is not UTF-8');
  var Name := CleanName(Entry.Name, 'the name');
  if (Name = '') and (Entry.Kind <> TTarEntryKind.Directory) then
    Fail('the name is that of the root');
  case Entry.Kind of
    TTarEntryKind.CharDevice, TTarEntryKind.BlockDevice: Fail('devices are not extracted');
    TTarEntryKind.Fifo: Fail('FIFOs are not extracted');
    TTarEntryKind.Other: Fail('the type of the entry is not known');
  end;
  if FScope = nil then
    OpenRoot(Name = '');
  try
    ExtractChecked(Name, Entry, Reader);
  except
    on E: EInOutError do
    begin
      FailOut(E);
      raise;
    end;
  end;
end;

// Extracts an entry with the clean name Name.
procedure TTarExtractor.ExtractChecked(
  const Name: string;
  const Entry: TTarEntry;
  Reader: TTarReader
);
begin
  WalkParents(Name, Reader);
  case Entry.Kind of
    TTarEntryKind.RegularFile:
      WriteFile(
        Name,
        Reader.Content,
        Allowed(Entry.Permissions),
        Entry.UserId,
        Entry.GroupId,
        Entry.Modified
      );
    TTarEntryKind.Directory: MakeDirectory(Name, Entry);
    TTarEntryKind.SymLink:
      MakeSymLink(Name, Entry.LinkTarget, Entry.UserId, Entry.GroupId);
    TTarEntryKind.HardLink: MakeLinked(Name, Entry, Reader);
  end;
  if (FMade <> nil) and (Entry.Kind in [TTarEntryKind.RegularFile, TTarEntryKind.HardLink]) then
    FMade.AddOrSetValue(Name, True);
end;

procedure TTarExtractor.FinishDirectory(const D: TPendingDirectory);
begin
  FEntryName := D.EntryName;
  var Target := InScope(D.Name);
  try
    if TTarExtractOption.Owner in FOptions then
      FScope.SetOwner(Target, D.UserId, D.GroupId, False);
    // Before the permissions, which may forbid it
    SetModified(Target, D.Modified);
    if FHasPermissions then
      FScope.SetPermissions(Target, D.Permissions);
  except
    on E: EInOutError do
    begin
      FailOut(E);
      raise;
    end;
  end;
end;

procedure TTarExtractor.Finish;
begin
  // What is below a directory before the directory itself, which may forbid the way there: made
  // later or not, its path is longer
  var Order := FPending.ToArray;
  TArray.Sort<TPendingDirectory>(
    Order,
    TComparer<TPendingDirectory>.Construct(
      function(const A, B: TPendingDirectory): Integer
      begin
        Result := Length(B.Name) - Length(A.Name);
      end
    )
  );
  var First: Exception := nil;
  for var D in Order do
    try
      FinishDirectory(D);
    except
      // The other directories are finished all the same
      on E: Exception do
        if First = nil then
          First := E;
    end;
  if First <> nil then
    raise First;
end;

{ TTarWriter }

procedure CopyAscii(var Dest: TBytes; Offset: Integer; const S: string);
begin
  var B := TEncoding.UTF8.GetBytes(S);
  BytesCopy(Dest, Offset, B, 0, Length(B));
end;

// Writes Value in Digits octal digits; the byte after them stays a NUL.
procedure PutOctal(var Header: TBytes; Offset, Digits: Integer; Value: Int64);
begin
  for var I := Offset + Digits - 1 downto Offset do
  begin
    Header[I] := Ord('0') + Byte(Value and 7);
    Value := Value shr 3;
  end;
end;

function IsAsciiBytes(const B: TBytes): Boolean;
begin
  for var X in B do
    if X >= $80 then
      Exit(False);
  Result := True;
end;

// The record `length key=value` and a line feed, whose length counts its own digits.
function ExtendedRecord(const Key: string; const Value: TBytes): TBytes;
begin
  var Rest := TEncoding.UTF8.GetBytes(' ' + Key + '=');
  var Size := Length(Rest) + Length(Value) + 1;
  var Total := Size + Length(IntToStr(Size));
  if Length(IntToStr(Total)) > Length(IntToStr(Size)) then
    Total := Size + Length(IntToStr(Total));
  Result := TEncoding.UTF8.GetBytes(IntToStr(Total)) + Rest + Value + [Byte(10)];
end;

// Where to cut a name of ustar in two at a `/`: the place of the `/`, or -1.
function PrefixCut(const Name: TBytes): Integer;
begin
  // The last byte may be the `/` of a directory, which is no place to cut
  var Last := Length(Name) - 2;
  if Last > PrefixSize then
    Last := PrefixSize;
  for var I := Last downto 1 do
    if Name[I] = Ord('/') then
    begin
      if Length(Name) - I - 1 <= NameSize then
        Exit(I);
      Break;
    end;
  Result := -1;
end;

// Bytes for a field of Size bytes when the whole is in an extended header: its start, in ASCII.
function Shortened(const Bytes: TBytes; Size: Integer): TBytes;
begin
  Result := Copy(Bytes, 0, Size);
  for var I := 0 to High(Result) do
    if Result[I] >= $80 then
      Result[I] := Ord('_');
end;

procedure PutBytes(var Header: TBytes; Offset: Integer; const Bytes: TBytes);
begin
  BytesCopy(Header, Offset, Bytes, 0, Length(Bytes));
end;

// Fills the fields that every header has.
procedure FinishHeader(var Header: TBytes; TypeFlag: Char);
begin
  Header[TypeAt] := Byte(Ord(TypeFlag));
  CopyAscii(Header, MagicAt, 'ustar');
  // The version, after the NUL of the magic
  CopyAscii(Header, MagicAt + 6, '00');
  PutOctal(Header, ChecksumAt, 6, HeaderSum(Header));
  Header[ChecksumAt + 6] := 0;
  Header[ChecksumAt + 7] := Ord(' ');
end;

function TypeFlagOf(Kind: TTarEntryKind): Char;
begin
  case Kind of
    TTarEntryKind.RegularFile: Result := '0';
    TTarEntryKind.HardLink: Result := '1';
    TTarEntryKind.SymLink: Result := '2';
    TTarEntryKind.CharDevice: Result := '3';
    TTarEntryKind.BlockDevice: Result := '4';
    TTarEntryKind.Directory: Result := '5';
    TTarEntryKind.Fifo: Result := '6';
  else
    raise ETarError.Create('an entry of the kind Other cannot be written');
  end;
end;

// The header of Entry with Size bytes of content, after an extended header with what does not
// fit into it.
function EncodeHeader(const Entry: TTarEntry; const Size: Int64): TBytes;
begin
  var TypeFlag := TypeFlagOf(Entry.Kind);
  var Name := Entry.NameBytes;
  var Link := Entry.LinkTargetBytes;
  if not Entry.IsLossy then
  begin
    Name := TEncoding.UTF8.GetBytes(Entry.Name);
    Link := TEncoding.UTF8.GetBytes(Entry.LinkTarget);
  end;
  var HasLink := Entry.Kind in [TTarEntryKind.SymLink, TTarEntryKind.HardLink];
  if Length(Name) = 0 then
    raise ETarError.Create('the name of an entry is empty');
  if HasLink and (Length(Link) = 0) then
    raise ETarError.Create('the link "' + Entry.Name + '" has no target');
  if (BytesIndexOf(Name, 0) >= 0) or (HasLink and (BytesIndexOf(Link, 0) >= 0)) then
    raise ETarError.Create('the name of an entry contains a NUL character');
  var EndsAsDirectory := Name[High(Name)] = Ord('/');
  if (Entry.Kind = TTarEntryKind.Directory) and not EndsAsDirectory then
    Name := Name + [Byte(Ord('/'))];
  // It would be read as a directory
  if (Entry.Kind = TTarEntryKind.RegularFile) and EndsAsDirectory then
    raise ETarError.Create('the name of the file "' + Entry.Name + '" ends with "/"');
  if (Entry.UserId < 0) or (Entry.GroupId < 0) then
    raise ETarError.Create('the owner of the entry "' + Entry.Name + '" is negative');

  var Extended: TBytes := nil;
  var Header: TBytes;
  SetLength(Header, BlockSize);

  // Names that are not ASCII go to the extended header, where they are UTF-8. Those that are
  // not even that stay in their fields if they fit, else the header says that they are bytes.
  if Entry.IsLossy and ((Length(Name) > NameSize) or (Length(Link) > NameSize)) then
    Extended := ExtendedRecord('hdrcharset', TEncoding.UTF8.GetBytes('BINARY'));
  var Plain := Entry.IsLossy or IsAsciiBytes(Name);
  var Cut := -1;
  if Plain and (Length(Name) > NameSize) and not Entry.IsLossy then
    Cut := PrefixCut(Name);
  if Plain and (Length(Name) <= NameSize) then
    PutBytes(Header, NameAt, Name)
  else if Cut > 0 then
  begin
    PutBytes(Header, PrefixAt, Copy(Name, 0, Cut));
    PutBytes(Header, NameAt, Copy(Name, Cut + 1, NameSize));
  end
  else
  begin
    Extended := Extended + ExtendedRecord('path', Name);
    PutBytes(Header, NameAt, Shortened(Name, NameSize));
  end;
  if HasLink then
    if (Length(Link) <= NameSize) and (Entry.IsLossy or IsAsciiBytes(Link)) then
      PutBytes(Header, LinkAt, Link)
    else
    begin
      Extended := Extended + ExtendedRecord('linkpath', Link);
      PutBytes(Header, LinkAt, Shortened(Link, NameSize));
    end;

  PutOctal(Header, ModeAt, 7, ModeOf(Entry.Permissions));
  // A number that does not fit is 0 in its field
  if Entry.UserId <= MaxOctal7 then
    PutOctal(Header, UserIdAt, 7, Entry.UserId)
  else
  begin
    Extended := Extended +
        ExtendedRecord('uid', TEncoding.UTF8.GetBytes(IntToStr(Entry.UserId)));
    PutOctal(Header, UserIdAt, 7, 0);
  end;
  if Entry.GroupId <= MaxOctal7 then
    PutOctal(Header, GroupIdAt, 7, Entry.GroupId)
  else
  begin
    Extended := Extended +
        ExtendedRecord('gid', TEncoding.UTF8.GetBytes(IntToStr(Entry.GroupId)));
    PutOctal(Header, GroupIdAt, 7, 0);
  end;
  if Size <= MaxOctal11 then
    PutOctal(Header, SizeAt, 11, Size)
  else
  begin
    Extended := Extended + ExtendedRecord('size', TEncoding.UTF8.GetBytes(IntToStr(Size)));
    PutOctal(Header, SizeAt, 11, 0);
  end;
  // Whole seconds, down: a fraction would need an extended header for nearly every file
  var Nanos := Entry.Modified.ToUnixNanos;
  var Seconds := Nanos div NanosPerSecond;
  if Nanos mod NanosPerSecond < 0 then
    Dec(Seconds);
  if (Seconds >= 0) and (Seconds <= MaxOctal11) then
    PutOctal(Header, ModifiedAt, 11, Seconds)
  else
  begin
    Extended := Extended +
        ExtendedRecord('mtime', TEncoding.UTF8.GetBytes(IntToStr(Seconds)));
    PutOctal(Header, ModifiedAt, 11, 0);
  end;

  var UserName := TEncoding.UTF8.GetBytes(Entry.UserName);
  var GroupName := TEncoding.UTF8.GetBytes(Entry.GroupName);
  // One byte less than the field: it ends with a NUL
  if (Length(UserName) < OwnerNameSize) and IsAsciiBytes(UserName) then
    PutBytes(Header, UserNameAt, UserName)
  else
    Extended := Extended + ExtendedRecord('uname', UserName);
  if (Length(GroupName) < OwnerNameSize) and IsAsciiBytes(GroupName) then
    PutBytes(Header, GroupNameAt, GroupName)
  else
    Extended := Extended + ExtendedRecord('gname', GroupName);

  var Major: Int64 := 0;
  var Minor: Int64 := 0;
  if Entry.Kind in [TTarEntryKind.CharDevice, TTarEntryKind.BlockDevice] then
  begin
    Major := Entry.DeviceMajor;
    Minor := Entry.DeviceMinor;
  end;
  if (Major > MaxOctal7) or (Minor > MaxOctal7) then
    raise ETarError.Create('the number of the device "' + Entry.Name + '" is too large');
  PutOctal(Header, MajorAt, 7, Major);
  PutOctal(Header, MinorAt, 7, Minor);
  FinishHeader(Header, TypeFlag);
  if Length(Extended) = 0 then
    Exit(Header);
  if Length(Extended) > MaxMetadataSize then
    raise ETarError.Create('the name of an entry is too long');

  var Before: TBytes;
  SetLength(Before, BlockSize);
  CopyAscii(Before, NameAt, 'PaxHeaders/entry');
  PutOctal(Before, ModeAt, 7, FileMode);
  PutOctal(Before, UserIdAt, 7, 0);
  PutOctal(Before, GroupIdAt, 7, 0);
  PutOctal(Before, SizeAt, 11, Length(Extended));
  PutOctal(Before, ModifiedAt, 11, 0);
  PutOctal(Before, MajorAt, 7, 0);
  PutOctal(Before, MinorAt, 7, 0);
  FinishHeader(Before, 'x');
  var Padding: TBytes;
  SetLength(Padding, (BlockSize - Length(Extended) mod BlockSize) mod BlockSize);
  Result := Before + Extended + Padding + Header;
end;

constructor TTarWriter.Create(Dest: TStream);
begin
  inherited Create;
  if Dest = nil then
    raise EArgumentNilException.Create('Dest is nil');
  FDest := Dest;
end;

destructor TTarWriter.Destroy;
begin
  // Dest is nil when Create raised
  if FDest <> nil then
    Close;
  inherited;
end;

procedure TTarWriter.CheckOpen;
begin
  if FClosed then
    raise ETarError.Create('the tar archive is closed');
  if FBroken then
    raise ETarError.Create('the archive cannot be written on after an error');
end;

procedure TTarWriter.AddEntry(const Entry: TTarEntry; Data: TStream);
begin
  CheckOpen;
  var Size: Int64 := 0;
  if Entry.Kind = TTarEntryKind.RegularFile then
    Size := Entry.Size;
  if Size < 0 then
    raise ETarError.Create('the size of the entry "' + Entry.Name + '" is negative');
  if (Size > 0) and (Data = nil) then
    raise EArgumentNilException.Create('Data is nil');
  var Header := EncodeHeader(Entry, Size);
  FBroken := True;
  FDest.WriteBuffer(Header, Length(Header));
  if Size > 0 then
  begin
    var Buffer: TBytes;
    if Size < ChunkSize then
      SetLength(Buffer, Integer(Size))
    else
      SetLength(Buffer, ChunkSize);
    var Left := Size;
    while Left > 0 do
    begin
      var N := Length(Buffer);
      if N > Left then
        N := Integer(Left);
      N := Data.Read(Buffer, 0, N);
      if N = 0 then
        raise ETarError.Create('the data of the entry "' + Entry.Name + '" ended before its size');
      FDest.WriteBuffer(Buffer, 0, N);
      Dec(Left, N);
    end;
    var Padding: TBytes;
    SetLength(Padding, Integer((BlockSize - Size mod BlockSize) mod BlockSize));
    FDest.WriteBuffer(Padding, Length(Padding));
  end;
  FBroken := False;
end;

// The time of an entry made from data: now, or 1970 without a clock.
function NowForEntry: TInstant;
begin
  try
    Result := TInstant.Now;
  except
    on ENotSupportedException do
      Result := TInstant.FromUnixNanos(0);
  end;
end;

procedure TTarWriter.Add(Data: TBytes; const ArchiveFileName: string);
begin
  Add(TBytesStream.Create(Data), ArchiveFileName);
end;

procedure TTarWriter.Add(Data: TStream; const ArchiveFileName: string);
begin
  CheckOpen;
  if Data = nil then
    raise EArgumentNilException.Create('Data is nil');
  if not Data.CanSeek then
    raise ETarError.Create('the size of the data is not known: give it to AddEntry');
  var E := Default(TTarEntry);
  E.Name := ArchiveFileName;
  E.Size := Data.Size - Data.Position;
  E.Permissions := PermissionsOf(FileMode);
  E.Modified := NowForEntry;
  AddEntry(E, Data);
end;

procedure TTarWriter.Add(const FileName, ArchiveFileName: string);
begin
  var Name := ArchiveFileName;
  if Name = '' then
    Name := ExtractFileName(ExcludeTrailingPathDelimiter(FileName));
  AddPath(FileName, Name, nil);
end;

// Links has the archive names of the files with other names, by their identities; nil when
// each file stands alone.
procedure TTarWriter.AddPath(
  const FileName, ArchiveFileName: string;
  Links: TDictionary<string, string>
);
begin
  CheckOpen;
  var Info := TFile.GetInfo(FileName, False);
  var E := Default(TTarEntry);
  E.Name := ArchiveFileName;
  var Mode := FileMode;
  case Info.Kind of
    TFileKind.fkFile: E.Kind := TTarEntryKind.RegularFile;
    TFileKind.fkDirectory:
    begin
      E.Kind := TTarEntryKind.Directory;
      Mode := DirectoryMode;
    end;
    TFileKind.fkSymLink:
    begin
      E.Kind := TTarEntryKind.SymLink;
      Mode := LinkMode;
      E.LinkTarget := TFile.GetSymLinkTarget(FileName);
      if PathDelim <> '/' then
        E.LinkTarget := StringReplace(E.LinkTarget, PathDelim, '/', [TReplaceFlag.rfReplaceAll]);
    end;
  else
    raise ETarError.Create(
      'cannot add "' + FileName + '": not a file, a directory or a symbolic link'
    );
  end;
  if Info.HasPermissions then
    E.Permissions := Info.Permissions
  else
    E.Permissions := PermissionsOf(Mode);
  if Info.HasModified then
    E.Modified := TInstant.FromUnixNanos(Info.Modified);
  if Info.HasOwner then
  begin
    E.UserId := Info.UserId;
    E.GroupId := Info.GroupId;
  end;
  if E.Kind <> TTarEntryKind.RegularFile then
  begin
    AddEntry(E);
    Exit;
  end;
  if (Links <> nil) and Info.HasIdentity and (Info.LinkCount > 1) then
  begin
    var Identity := Info.Device.ToString + ':' + Info.Inode.ToString;
    if Links.TryGetValue(Identity, E.LinkTarget) then
    begin
      E.Kind := TTarEntryKind.HardLink;
      AddEntry(E);
      Exit;
    end;
    Links.Add(Identity, ArchiveFileName);
  end;
  var Source := TFile.OpenRead(FileName);
  try
    E.Size := Source.Size;
    AddEntry(E, Source);
  finally
    Source.Close;
  end;
end;

procedure TTarWriter.AddContents(
  const Path, ArchivePath: string;
  Links: TDictionary<string, string>
);
begin
  // In the order of the code points
  for var Item in TDirectory.GetFileSystemEntries(Path) do
  begin
    var Name := ArchivePath + ExtractFileName(Item);
    AddPath(Item, Name, Links);
    if TFile.GetInfo(Item, False).Kind = TFileKind.fkDirectory then
      AddContents(Item, Name + '/', Links);
  end;
end;

procedure TTarWriter.AddDirectoryContents(const Path, ArchivePath: string);
begin
  CheckOpen;
  var Prefix := ArchivePath;
  if (Prefix <> '') and not Prefix.EndsWith('/') then
    Prefix := Prefix + '/';
  var Links := TDictionary<string, string>.Create;
  try
    AddContents(Path, Prefix, Links);
  finally
    Links.Free;
  end;
end;

procedure TTarWriter.Close;
begin
  if FClosed then
    Exit;
  FClosed := True;
  // An archive that ends in the middle of an entry must not look complete
  if FBroken then
    Exit;
  var Zeros: TBytes;
  SetLength(Zeros, 2 * BlockSize);
  FDest.WriteBuffer(Zeros, Length(Zeros));
end;

end.
