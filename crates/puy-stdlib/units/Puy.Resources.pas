unit Puy.Resources;

// The files a program carries with it (docs/spec/stdlib/Puy.Resources/README.md): those named by
// `resources` in `puy.toml`, embedded in the built program, read from the disk by `puy run`.

interface

uses
  System.Classes,
  System.SysUtils;

type
  // How an embedded file is kept (docs/spec/build.md 5.5): its contents, or only gzip bytes of
  // them. The files read from the disk are all kept as they are.
  TResourceEncoding = (reIdentity, reGzip);

  // A file of the catalog of the files (TResources.Catalog, TResourceFileSystem.Entry).
  TResourceEntry = record
    // Its name from the root of the package (a full name when Catalog was given one)
    Name: string;
    // The size of its contents
    Size: Int64;
    // The SHA-256 of its contents in lowercase hexadecimal; '' for a file on the disk
    Digest: string;
    Encoding: TResourceEncoding;
    // The size and SHA-256 of the bytes it is kept as (Size and Digest for reIdentity)
    StoredSize: Int64;
    StoredDigest: string;
  end;

  // Reads the files of the package of the calling unit by their names from the root of the
  // package (`templates/page.html`), or the files of another package by full names
  // (`@acme/tz/data/zones.bin`).
  TResources = class
  public
    // Whether Name is a file (not a directory).
    class function Exists(const Name: string): Boolean; static;
    class function ReadAllBytes(const Name: string): TBytes; static;
    // The text of a UTF-8 file, without its byte order mark.
    class function ReadAllText(const Name: string): string; static;
    // A stream on the bytes of the file.
    class function OpenRead(const Name: string): TStream; static;
    // The names of the files under Dir ('' for all), at any depth, in name order.
    class function List(const Dir: string = ''): TArray<string>; static;
    // The files under Dir as List gives them, with their sizes, SHA-256 and how they are kept.
    class function Catalog(const Dir: string = ''): TArray<TResourceEntry>; static;
    // The files of the package of the calling unit as a read-only file system.
    class function FileSystem: IFileSystem; static;
  end;

  // The read-only file system TResources.FileSystem returns. Its paths are names from the root
  // of the package, with `/` or `\` between the parts; Canonicalize gives them with a leading
  // `/` (the root is `/`).
  TResourceFileSystem = class sealed(TRefObject, IFileSystem)
  private
    FPackage: Int64;
    function NameOf(const Path: string): string;
  public
    constructor Create(const APackage: Int64);
    function OpenFile(const Path: string; Mode: TFileOpenMode): IFileHandle;
    function GetInfo(const Path: string; FollowLink: Boolean): TFileSystemInfo;
    function ListDirectory(const Path: string): TArray<TFileSystemEntry>;
    procedure CreateDirectory(const Path: string; Recursive: Boolean);
    procedure RemoveDirectory(const Path: string);
    procedure RemoveFile(const Path: string);
    procedure Rename(const OldPath, NewPath: string);
    procedure CopyFile(const Source, Dest: string);
    procedure SetTime(const Path: string; Kind: TFileTimeKind; const Nanos: Int64);
    procedure SetReadOnly(const Path: string; ReadOnly: Boolean);
    function Canonicalize(const Path: string): string;
    // The SHA-256 of the contents of an embedded file in lowercase hexadecimal; '' for a file
    // on the disk.
    function Digest(const Path: string): string;
    // The entry of the catalog of the file Path.
    function Entry(const Path: string): TResourceEntry;
    // The bytes the file Path is kept as: the gzip bytes of a file kept as gzip, else its
    // contents (as OpenFile).
    function OpenStored(const Path: string): IFileHandle;
  end;

implementation

uses
  Puy.Resources.Native,
  System.StrUtils,
  System.ZLib;

type
  // A file of TResourceFileSystem: its bytes, read when it was opened.
  TResourceFileHandle = class(TRefObject, IFileHandle)
  private
    FBytes: TBytes;
    FPosition: Int64;
  public
    constructor Create(const ABytes: TBytes);
    function Read(Count: Integer): TArray<Byte>;
    procedure Write(const Bytes: TArray<Byte>; Offset, Count: Integer);
    function Seek(const Offset: Int64; Origin: TFileSeekOrigin): Int64;
    function GetSize: Int64;
    procedure SetSize(const Size: Int64);
    procedure Flush;
    procedure Close;
  end;

  // A file of TResourceFileSystem kept as gzip: its gzip bytes, read when it was opened, and
  // its contents decompressed as they are read. A seek back decompresses again from the start.
  TResourceGzipHandle = class(TRefObject, IFileHandle)
  private
    // The name of the file, for the message of damaged gzip bytes
    FName: string;
    FStored: TBytes;
    FSize: Int64;
    FPosition: Int64;
    // How far the contents are decompressed, and the decompression (nil before the first read)
    FDecoded: Int64;
    FStream: TZDecompressionStream;
    procedure Restart;
    function Decode(var Buffer: TBytes; Offset, Count: Integer): Integer;
  public
    constructor Create(const AName: string; const AStored: TBytes; const ASize: Int64);
    function Read(Count: Integer): TArray<Byte>;
    procedure Write(const Bytes: TArray<Byte>; Offset, Count: Integer);
    function Seek(const Offset: Int64; Origin: TFileSeekOrigin): Int64;
    function GetSize: Int64;
    procedure SetSize(const Size: Int64);
    procedure Flush;
    procedure Close;
  end;

function ResourceError(const Message: string; Kind: TIOErrorKind): EInOutError;
begin
  Result := EInOutError.Create(Message);
  Result.ErrorKind := Kind;
end;

function ReadOnlyError(const Path: string): EInOutError;
begin
  Result := ResourceError(
    'the resources are read-only (' + QuotedStr(Path) + ')',
    TIOErrorKind.ekPermissionDenied
  );
end;

function NotFoundError(const Package: Int64; const Name, Written: string): EFileNotFoundException;
begin
  Result := EFileNotFoundException.Create(
    Puy.Resources.Native.MissingMessage(
      Package,
      Name,
      Written
    )
  );
  Result.ErrorKind := TIOErrorKind.ekNotFound;
end;

function EntryOf(const Info: TNativeResourceEntryInfo; const Name: string): TResourceEntry;
begin
  Result := Default(TResourceEntry);
  Result.Name := Name;
  Result.Size := Info.Size;
  Result.Digest := Info.Digest;
  if Info.Gzip then
    Result.Encoding := TResourceEncoding.reGzip
  else
    Result.Encoding := TResourceEncoding.reIdentity;
  Result.StoredSize := Info.StoredSize;
  Result.StoredDigest := Info.StoredDigest;
end;

// What goes before the names from the root of a package that List and Catalog give for the
// directory Dir as written, resolved to Name: a full name gives full names back (`@owner/name/`),
// any other name ''.
function FullNamePrefix(const Dir, Name: string): string;
begin
  Result := '';
  if StartsStr('@', Dir) then
  begin
    Result := Copy(Dir, 1, Length(Dir) - Length(Name));
    if (Result <> '') and not EndsStr('/', Result) then
      Result := Result + '/';
  end;
end;

// The bytes of the file Written names, for the caller of TResources.
function ReadFile(const Written: string): TBytes;
begin
  var Name := Puy.Resources.Native.Resolve(Puy.Resources.Native.CallerPackage, Written, False);
  var Found := Puy.Resources.Native.Read(Name.Package, Name.Name);
  if not Found.Found then
    raise NotFoundError(Name.Package, Name.Name, Written);
  Result := Found.Bytes;
end;

{ TResources }

class function TResources.Exists(const Name: string): Boolean;
begin
  var Resolved := Puy.Resources.Native.Resolve(Puy.Resources.Native.CallerPackage, Name, False);
  Result := Puy.Resources.Native.Info(Resolved.Package, Resolved.Name).Kind = 1;
end;

class function TResources.ReadAllBytes(const Name: string): TBytes;
begin
  Result := ReadFile(Name);
end;

class function TResources.ReadAllText(const Name: string): string;
begin
  var Bytes := ReadFile(Name);
  var Skip := 0;
  if (Length(Bytes) >= 3) and (Bytes[0] = $EF) and (Bytes[1] = $BB) and (Bytes[2] = $BF) then
    Skip := 3;
  Result := TEncoding.UTF8.GetString(Bytes, Skip, Length(Bytes) - Skip);
end;

class function TResources.OpenRead(const Name: string): TStream;
begin
  Result := TBytesStream.Create(ReadFile(Name));
end;

class function TResources.List(const Dir: string): TArray<string>;
begin
  var Resolved := Puy.Resources.Native.Resolve(Puy.Resources.Native.CallerPackage, Dir, True);
  Result := Puy.Resources.Native.List(Resolved.Package, Resolved.Name);
  var Prefix := FullNamePrefix(Dir, Resolved.Name);
  for var I := 0 to High(Result) do
    Result[I] := Prefix + Result[I];
end;

class function TResources.Catalog(const Dir: string): TArray<TResourceEntry>;
begin
  var Resolved := Puy.Resources.Native.Resolve(Puy.Resources.Native.CallerPackage, Dir, True);
  var Entries := Puy.Resources.Native.Catalog(Resolved.Package, Resolved.Name);
  var Prefix := FullNamePrefix(Dir, Resolved.Name);
  SetLength(Result, Length(Entries));
  for var I := 0 to High(Entries) do
    Result[I] := EntryOf(Entries[I], Prefix + Entries[I].Name);
end;

class function TResources.FileSystem: IFileSystem;
begin
  Result := TResourceFileSystem.Create(Puy.Resources.Native.CallerPackage);
end;

{ TResourceFileHandle }

constructor TResourceFileHandle.Create(const ABytes: TBytes);
begin
  inherited Create;
  FBytes := ABytes;
end;

function TResourceFileHandle.Read(Count: Integer): TArray<Byte>;
begin
  var Left := Length(FBytes) - FPosition;
  if Left < 0 then
    Left := 0;
  if Count > Left then
    Count := Left;
  SetLength(Result, Count);
  if Count > 0 then
    BytesCopy(Result, 0, FBytes, FPosition, Count);
  FPosition := FPosition + Count;
end;

procedure TResourceFileHandle.Write(const Bytes: TArray<Byte>; Offset, Count: Integer);
begin
  raise ReadOnlyError('');
end;

function TResourceFileHandle.Seek(const Offset: Int64; Origin: TFileSeekOrigin): Int64;
begin
  var Base: Int64 := 0;
  case Origin of
    TFileSeekOrigin.fsoCurrent: Base := FPosition;
    TFileSeekOrigin.fsoEnd: Base := Length(FBytes);
  end;
  // Not before the start, as TMemoryFileSystem's files (Puy.Testing)
  if (Offset < -Base) or (Offset > High(Int64) - Base) then
    raise ResourceError('seek position is out of range', TIOErrorKind.ekOther);
  FPosition := Base + Offset;
  Result := FPosition;
end;

function TResourceFileHandle.GetSize: Int64;
begin
  Result := Length(FBytes);
end;

procedure TResourceFileHandle.SetSize(const Size: Int64);
begin
  raise ReadOnlyError('');
end;

procedure TResourceFileHandle.Flush;
begin
end;

procedure TResourceFileHandle.Close;
begin
end;

{ TResourceGzipHandle }

constructor TResourceGzipHandle.Create(
  const AName: string;
  const AStored: TBytes;
  const ASize: Int64
);
begin
  inherited Create;
  FName := AName;
  FStored := AStored;
  FSize := ASize;
end;

procedure TResourceGzipHandle.Restart;
begin
  FStream := TZDecompressionStream.Create(TBytesStream.Create(FStored), 31);
  FDecoded := 0;
end;

// Decompresses up to Count bytes into Buffer at Offset; fewer only at the end of the contents.
function TResourceGzipHandle.Decode(var Buffer: TBytes; Offset, Count: Integer): Integer;
begin
  Result := 0;
  while Result < Count do
  begin
    var N := FStream.Read(Buffer, Offset + Result, Count - Result);
    if N = 0 then
      Break;
    Inc(Result, N);
  end;
  Inc(FDecoded, Result);
end;

// The gzip bytes of the file Name give fewer bytes than the catalog says (only a damaged
// module), as the Rust part words it for TResources.
function DamagedError(const Name: string): EInOutError;
begin
  Result := ResourceError(
    'the resource `' + Name + '` is damaged: its size differs from the catalog',
    TIOErrorKind.ekOther
  );
end;

function TResourceGzipHandle.Read(Count: Integer): TArray<Byte>;
const
  // How much of the contents before the position is decompressed at a time
  SkipChunk = 32 * 1024;
begin
  var Left := FSize - FPosition;
  if Left < 0 then
    Left := 0;
  if Count > Left then
    Count := Left;
  Result := [];
  if Count <= 0 then
    Exit;
  if (FStream = nil) or (FDecoded > FPosition) then
    Restart;
  // Skip the contents before the position
  var Skipped: TBytes;
  while FDecoded < FPosition do
  begin
    var Step := FPosition - FDecoded;
    if Step > SkipChunk then
      Step := SkipChunk;
    SetLength(Skipped, Step);
    if Decode(Skipped, 0, Step) < Step then
      raise DamagedError(FName);
  end;
  SetLength(Result, Count);
  var N := Decode(Result, 0, Count);
  if N < Count then
    raise DamagedError(FName);
  FPosition := FPosition + N;
end;

procedure TResourceGzipHandle.Write(const Bytes: TArray<Byte>; Offset, Count: Integer);
begin
  raise ReadOnlyError('');
end;

function TResourceGzipHandle.Seek(const Offset: Int64; Origin: TFileSeekOrigin): Int64;
begin
  var Base: Int64 := 0;
  case Origin of
    TFileSeekOrigin.fsoCurrent: Base := FPosition;
    TFileSeekOrigin.fsoEnd: Base := FSize;
  end;
  if (Offset < -Base) or (Offset > High(Int64) - Base) then
    raise ResourceError('seek position is out of range', TIOErrorKind.ekOther);
  FPosition := Base + Offset;
  Result := FPosition;
end;

function TResourceGzipHandle.GetSize: Int64;
begin
  Result := FSize;
end;

procedure TResourceGzipHandle.SetSize(const Size: Int64);
begin
  raise ReadOnlyError('');
end;

procedure TResourceGzipHandle.Flush;
begin
end;

procedure TResourceGzipHandle.Close;
begin
  FStream := nil;
end;

{ TResourceFileSystem }

constructor TResourceFileSystem.Create(const APackage: Int64);
begin
  inherited Create;
  FPackage := APackage;
end;

// The name of Path from the root of the package: `\` is `/`, empty and `.` parts are dropped,
// `..` goes up (not above the root).
function TResourceFileSystem.NameOf(const Path: string): string;
begin
  var Parts: TArray<string> := [];
  for var Part in SplitString(StringReplace(Path, '\', '/', [TReplaceFlag.rfReplaceAll]), '/') do
    if Part = '..' then
    begin
      if Length(Parts) > 0 then
        SetLength(Parts, Length(Parts) - 1);
    end
    else if (Part <> '') and (Part <> '.') then
    begin
      SetLength(Parts, Length(Parts) + 1);
      Parts[High(Parts)] := Part;
    end;
  Result := string.Join('/', Parts);
end;

function TResourceFileSystem.OpenFile(const Path: string; Mode: TFileOpenMode): IFileHandle;
begin
  if Mode <> TFileOpenMode.omRead then
    raise ReadOnlyError(Path);
  var Name := NameOf(Path);
  var Info := Puy.Resources.Native.Info(FPackage, Name);
  var Found := Puy.Resources.Native.ReadStored(FPackage, Name);
  if (Info.Kind <> 1) or not Found.Found then
    raise ResourceError(
      Puy.Resources.Native.MissingMessage(FPackage, Name, Path),
      TIOErrorKind.ekNotFound
    );
  if Info.Gzip then
    Result := TResourceGzipHandle.Create(Name, Found.Bytes, Info.Size)
  else
    Result := TResourceFileHandle.Create(Found.Bytes);
end;

function TResourceFileSystem.GetInfo(const Path: string; FollowLink: Boolean): TFileSystemInfo;
begin
  var Name := NameOf(Path);
  var Info := Puy.Resources.Native.Info(FPackage, Name);
  if Info.Kind = 0 then
    raise ResourceError(
      Puy.Resources.Native.MissingMessage(FPackage, Name, Path),
      TIOErrorKind.ekNotFound
    );
  Result := Default(TFileSystemInfo);
  if Info.Kind = 2 then
    Result.Kind := TFileKind.fkDirectory
  else
    Result.Kind := TFileKind.fkFile;
  Result.Size := Info.Size;
  Result.ReadOnly := True;
  Result.HasModified := Info.HasModified;
  Result.Modified := Info.Modified;
end;

function TResourceFileSystem.ListDirectory(const Path: string): TArray<TFileSystemEntry>;
begin
  var Name := NameOf(Path);
  if Puy.Resources.Native.Info(FPackage, Name).Kind <> 2 then
    raise ResourceError(
      Puy.Resources.Native.MissingMessage(FPackage, Name, Path),
      TIOErrorKind.ekNotFound
    );
  var Entries := Puy.Resources.Native.Entries(FPackage, Name);
  SetLength(Result, Length(Entries));
  for var I := 0 to High(Entries) do
  begin
    Result[I].Name := Entries[I].Name;
    if Entries[I].Directory then
      Result[I].Kind := TFileKind.fkDirectory
    else
      Result[I].Kind := TFileKind.fkFile;
  end;
end;

procedure TResourceFileSystem.CreateDirectory(const Path: string; Recursive: Boolean);
begin
  raise ReadOnlyError(Path);
end;

procedure TResourceFileSystem.RemoveDirectory(const Path: string);
begin
  raise ReadOnlyError(Path);
end;

procedure TResourceFileSystem.RemoveFile(const Path: string);
begin
  raise ReadOnlyError(Path);
end;

procedure TResourceFileSystem.Rename(const OldPath, NewPath: string);
begin
  raise ReadOnlyError(OldPath);
end;

procedure TResourceFileSystem.CopyFile(const Source, Dest: string);
begin
  raise ReadOnlyError(Dest);
end;

procedure TResourceFileSystem.SetTime(const Path: string; Kind: TFileTimeKind; const Nanos: Int64);
begin
  raise ReadOnlyError(Path);
end;

procedure TResourceFileSystem.SetReadOnly(const Path: string; ReadOnly: Boolean);
begin
  raise ReadOnlyError(Path);
end;

function TResourceFileSystem.Canonicalize(const Path: string): string;
begin
  var Name := NameOf(Path);
  if Puy.Resources.Native.Info(FPackage, Name).Kind = 0 then
    raise ResourceError(
      Puy.Resources.Native.MissingMessage(FPackage, Name, Path),
      TIOErrorKind.ekNotFound
    );
  Result := '/' + Name;
end;

function TResourceFileSystem.Digest(const Path: string): string;
begin
  Result := Puy.Resources.Native.Info(FPackage, NameOf(Path)).Digest;
end;

function TResourceFileSystem.Entry(const Path: string): TResourceEntry;
begin
  var Name := NameOf(Path);
  var Info := Puy.Resources.Native.Info(FPackage, Name);
  if Info.Kind <> 1 then
    raise ResourceError(
      Puy.Resources.Native.MissingMessage(FPackage, Name, Path),
      TIOErrorKind.ekNotFound
    );
  var Native := Default(TNativeResourceEntryInfo);
  Native.Size := Info.Size;
  Native.Digest := Info.Digest;
  Native.Gzip := Info.Gzip;
  Native.StoredSize := Info.StoredSize;
  Native.StoredDigest := Info.StoredDigest;
  Result := EntryOf(Native, Name);
end;

function TResourceFileSystem.OpenStored(const Path: string): IFileHandle;
begin
  var Name := NameOf(Path);
  var Found := Puy.Resources.Native.ReadStored(FPackage, Name);
  if (Puy.Resources.Native.Info(FPackage, Name).Kind <> 1) or not Found.Found then
    raise ResourceError(
      Puy.Resources.Native.MissingMessage(FPackage, Name, Path),
      TIOErrorKind.ekNotFound
    );
  Result := TResourceFileHandle.Create(Found.Bytes);
end;

end.
