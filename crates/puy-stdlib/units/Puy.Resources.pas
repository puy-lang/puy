unit Puy.Resources;

// The files a program carries with it (docs/spec/stdlib/Puy.Resources/README.md): those named by
// `resources` in `puy.toml`, embedded in the built program, read from the disk by `puy run`.

interface

uses
  System.Classes,
  System.SysUtils;

type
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
    // The SHA-256 of an embedded file in lowercase hexadecimal; '' for a file on the disk.
    function Digest(const Path: string): string;
  end;

implementation

uses
  Puy.Resources.Native,
  System.StrUtils;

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
  // A full name gives full names back
  if StartsStr('@', Dir) then
  begin
    var Prefix := Copy(Dir, 1, Length(Dir) - Length(Resolved.Name));
    if (Prefix <> '') and not EndsStr('/', Prefix) then
      Prefix := Prefix + '/';
    for var I := 0 to High(Result) do
      Result[I] := Prefix + Result[I];
  end;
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
  var Found := Puy.Resources.Native.Read(FPackage, Name);
  if not Found.Found then
    raise ResourceError(
      Puy.Resources.Native.MissingMessage(FPackage, Name, Path),
      TIOErrorKind.ekNotFound
    );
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

end.
