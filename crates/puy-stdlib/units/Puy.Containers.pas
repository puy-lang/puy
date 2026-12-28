unit Puy.Containers;

// What a tool that starts containers needs of Linux besides the namespaces of TCommand
// (docs/spec/stdlib/Puy.Containers/README.md): mounts, the switch of the root, the host name and
// devices. Each call counts for the whole process, and is made by a part of the program that
// TCommand.CreateRole started in new namespaces.

interface

uses
  Puy.Paths,
  System.SysUtils;

type
  // What a mount forbids: writing, set-user-ID programs, devices, programs.
  TMountFlag = (ReadOnly, NoSuid, NoDev, NoExec);
  TMountFlags = set of TMountFlag;

  // One mount that this process sees.
  TMountInfo = record
    Target: string;
    Source: string;
    Kind: string;
    // The part of the file system that is shown: `/`, or the directory a Bind took
    Root: string;
    Options: TArray<string>;
    // False when a text above has bytes that are not UTF-8, written as `\377`: not a path to use
    IsExact: Boolean;
  end;

  // Each of Mount, Bind and Unmount takes the place of the mount as a path, or as a Name in a
  // Directory held open. The second is for names in an image: no link in it, and no program that
  // changes it meanwhile, leads the mount out of Directory. Directory must be one of the host's
  // file system, and not opened with FollowOutside; Name must not end in `.` or `..`.
  TMounts = class abstract
  public
    // Each of Options goes to the file system (`mode=755`); what every file system has is in Flags.
    class procedure Mount(
      const Kind, Source, Target: string;
      const Options: array of string;
      Flags: TMountFlags = []
    ); overload; static;
    class procedure Mount(
      const Kind, Source: string;
      const Directory: TDirectoryScope;
      const Name: string;
      const Options: array of string;
      Flags: TMountFlags = []
    ); overload; static;
    // Shows Source on Target too, with the mounts below it unless Recursive is False.
    class procedure Bind(
      const Source, Target: string;
      Flags: TMountFlags = [];
      Recursive: Boolean = True
    ); overload; static;
    class procedure Bind(
      const Source: string;
      const Directory: TDirectoryScope;
      const Name: string;
      Flags: TMountFlags = [];
      Recursive: Boolean = True
    ); overload; static;
    // With Detach, a mount in use goes out of sight now and ends with its last use.
    class procedure Unmount(const Target: string; Detach: Boolean = False); overload; static;
    // A link as the last part of Name is not followed, unlike in Mount and Bind.
    class procedure Unmount(
      const Directory: TDirectoryScope;
      const Name: string;
      Detach: Boolean = False
    ); overload; static;
    // Keeps the changes of the mounts from Target on in this namespace.
    class procedure MakePrivate(const Target: string = '/'); static;
    class function List: TArray<TMountInfo>; static;
    // Path as `lowerdir`, `upperdir` and `workdir` of the kind `overlay` take it.
    class function OverlayPath(const Path: string): string; static;
  end;

  TContainer = class abstract
  public
    // Makes the mount NewRoot the root of this process and takes the old one away. Refused in the
    // mount namespace of the program that started this one with a role.
    class procedure SwitchRoot(const NewRoot: string); static;
    class procedure SetHostName(const Name: string); static;
    // The permissions are exact, whatever the umask is; without them, 666 for a character device
    // and 660 for a block device.
    class procedure MakeCharDevice(const Path: string; Major, Minor: Cardinal); overload; static;
    class procedure MakeCharDevice(
      const Path: string;
      Major, Minor: Cardinal;
      const Permissions: TFilePermissions
    ); overload; static;
    class procedure MakeBlockDevice(const Path: string; Major, Minor: Cardinal); overload; static;
    class procedure MakeBlockDevice(
      const Path: string;
      Major, Minor: Cardinal;
      const Permissions: TFilePermissions
    ); overload; static;
  end;

implementation

uses
  // The Rust part of the unit (crates/puy-stdlib-ext; docs/design/stdlib.md 3.1)
  Puy.Containers.Native,
  Puy.Process,
  System.IOUtils;

procedure CheckText(const Value, Operation, Field: string);
begin
  if Value = '' then
    raise EArgumentException.Create(Operation + ': the ' + Field + ' is empty');
  if Pos(#0, Value) <> 0 then
    raise EArgumentException.Create(Operation + ': the ' + Field + ' contains #0');
end;

// The bits of the native boundary, in the order of TMountFlag.
function FlagBits(Flags: TMountFlags): Cardinal;
begin
  Result := 0;
  for var Flag in Flags do
    Result := Result or (Cardinal(1) shl Ord(Flag));
end;

// Whether the kernel would read Option as two. The kind `overlay` alone takes `\,` as a comma.
function HasComma(const Option: string; Escapes: Boolean): Boolean;
begin
  var Escaped := False;
  for var C in Option do
  begin
    if (C = ',') and not Escaped then
      Exit(True);
    Escaped := Escapes and (C = '\') and not Escaped;
  end;
  Result := False;
end;

{ TMounts }

type
  // Uses TDirectoryScope's protected functions.
  TScopeLayer = class(TDirectoryScope)
  public
    class function Of_(const Directory: TDirectoryScope): IDirectoryScope; static;
  end;

  // Uses TFileSystem's protected functions.
  THostDirectories = class(TFileSystem)
  public
    class procedure CheckName(const Name: string); static;
    // The place Name of Scope; What names the operation in the messages.
    class function Find(
      const Scope: IDirectoryScope;
      const Name, What: string;
      Mounted: Boolean
    ): TMountPlace; static;
  end;

class function TScopeLayer.Of_(const Directory: TDirectoryScope): IDirectoryScope;
begin
  Result := LowerLayer(Directory);
end;

class procedure THostDirectories.CheckName(const Name: string);
begin
  CheckScopeName(Name, True);
end;

class function THostDirectories.Find(
  const Scope: IDirectoryScope;
  const Name, What: string;
  Mounted: Boolean
): TMountPlace;
begin
  RequireLinux(What);
  var Handle := HostScopeHandle(Scope);
  if Handle = nil then
  begin
    var Failure := ENotSupportedException.Create(
      'cannot ' + What + ': the directory is not one of the host''s file system'
    );
    Failure.ErrorKind := TIOErrorKind.ekUnsupported;
    raise Failure;
  end;
  Result := OpenPlace(Handle, Name, Mounted, What);
end;

// Checks where Operation is to take place, before anything is done.
function ScopeFor(
  const Operation: string;
  const Directory: TDirectoryScope;
  const Name: string
): IDirectoryScope;
begin
  if Directory = nil then
    raise EArgumentException.Create(Operation + ': the directory is nil');
  CheckText(Name, Operation, 'name');
  THostDirectories.CheckName(Name);
  if Directory.Links = TScopeLinks.FollowOutside then
    raise EArgumentException.Create(Operation + ': the directory was opened with FollowOutside');
  Result := TScopeLayer.Of_(Directory);
end;

// Name in Directory, for the messages. TPath.Combine would leave an absolute Name alone.
function PlaceText(const Directory: TDirectoryScope; const Name: string): string;
begin
  Result := Directory.Path;
  if not Result.EndsWith('/') then
    Result := Result + '/';
  Result := Result + Name;
end;

function MountText(const Source, Target: string): string;
begin
  Result := 'mount `' + Source + '` on `' + Target + '`';
end;

function BindText(const Source, Target: string): string;
begin
  Result := 'bind `' + Source + '` on `' + Target + '`';
end;

function UnmountText(const Target: string): string;
begin
  Result := 'unmount `' + Target + '`';
end;

// Checks Kind, Source and Options, and returns the options as the kernel takes them.
function CheckMount(const Kind, Source: string; const Options: array of string): string;
const
  Operation = 'TMounts.Mount';
  // The kernel reads one page with its #0, and cuts the rest without a word
  MaxOptions = 4095;
begin
  CheckText(Kind, Operation, 'kind');
  CheckText(Source, Operation, 'source');
  for var Option in Options do
  begin
    CheckText(Option, Operation, 'option');
    if HasComma(Option, Kind = 'overlay') then
      raise EArgumentException.Create(Operation + ': the option `' + Option + '` contains a comma');
  end;
  Result := string.Join(',', Options);
  if TEncoding.UTF8.GetByteCount(Result) > MaxOptions then
    raise EArgumentException.Create(
      Operation + ': the options are longer than ' + IntToStr(MaxOptions) + ' bytes'
    );
end;

class procedure TMounts.Mount(
  const Kind, Source, Target: string;
  const Options: array of string;
  Flags: TMountFlags
);
begin
  var Joined := CheckMount(Kind, Source, Options);
  CheckText(Target, 'TMounts.Mount', 'target');
  var What := MountText(Source, Target);
  Puy.Containers.Native.Mount(What, Kind, Source, Target, nil, Joined, FlagBits(Flags));
end;

class procedure TMounts.Mount(
  const Kind, Source: string;
  const Directory: TDirectoryScope;
  const Name: string;
  const Options: array of string;
  Flags: TMountFlags
);
begin
  var Joined := CheckMount(Kind, Source, Options);
  var Scope := ScopeFor('TMounts.Mount', Directory, Name);
  var What := MountText(Source, PlaceText(Directory, Name));
  var Place := THostDirectories.Find(Scope, Name, What, False);
  Puy.Containers.Native.Mount(What, Kind, Source, '', Place, Joined, FlagBits(Flags));
end;

class procedure TMounts.Bind(
  const Source, Target: string;
  Flags: TMountFlags;
  Recursive: Boolean
);
begin
  CheckText(Source, 'TMounts.Bind', 'source');
  CheckText(Target, 'TMounts.Bind', 'target');
  Puy.Containers.Native.Bind(
    BindText(Source, Target),
    Source,
    Target,
    nil,
    FlagBits(Flags),
    Recursive
  );
end;

class procedure TMounts.Bind(
  const Source: string;
  const Directory: TDirectoryScope;
  const Name: string;
  Flags: TMountFlags;
  Recursive: Boolean
);
begin
  CheckText(Source, 'TMounts.Bind', 'source');
  var Scope := ScopeFor('TMounts.Bind', Directory, Name);
  var What := BindText(Source, PlaceText(Directory, Name));
  var Place := THostDirectories.Find(Scope, Name, What, False);
  Puy.Containers.Native.Bind(What, Source, '', Place, FlagBits(Flags), Recursive);
end;

class procedure TMounts.Unmount(const Target: string; Detach: Boolean);
begin
  CheckText(Target, 'TMounts.Unmount', 'target');
  Puy.Containers.Native.Unmount(UnmountText(Target), Target, Detach);
end;

class procedure TMounts.Unmount(
  const Directory: TDirectoryScope;
  const Name: string;
  Detach: Boolean
);
begin
  var Scope := ScopeFor('TMounts.Unmount', Directory, Name);
  var What := UnmountText(PlaceText(Directory, Name));
  var Place := THostDirectories.Find(Scope, Name, What, True);
  Place.Unmount(What, Detach);
end;

class procedure TMounts.MakePrivate(const Target: string);
begin
  CheckText(Target, 'TMounts.MakePrivate', 'target');
  Puy.Containers.Native.MakePrivate(Target);
end;

// The parts of Bytes between Separator, which may be empty.
function Split(const Bytes: TBytes; Separator: Byte): TArray<TBytes>;
begin
  Result := nil;
  var Start := 0;
  for var I := 0 to Length(Bytes) do
    if (I = Length(Bytes)) or (Bytes[I] = Separator) then
    begin
      Result := Result + [Copy(Bytes, Start, I - Start)];
      Start := I + 1;
    end;
end;

// Field with the characters that the kernel writes as `\040` put back.
function Unescape(const Field: TBytes): TBytes;
  function IsOctal(Index: Integer): Boolean;
  begin
    Result := (Index < Length(Field)) and (Field[Index] >= Ord('0')) and (Field[Index] <= Ord('7'));
  end;

begin
  SetLength(Result, Length(Field));
  var Count := 0;
  var I := 0;
  while I < Length(Field) do
  begin
    var Value := Integer(Field[I]);
    if (Value = Ord('\')) and IsOctal(I + 1) and IsOctal(I + 2) and IsOctal(I + 3) then
    begin
      Value := (Field[I + 1] and 7) * 64 + (Field[I + 2] and 7) * 8 + (Field[I + 3] and 7);
      Inc(I, 3);
    end;
    Result[Count] := Byte(Value and $FF);
    Inc(Count);
    Inc(I);
  end;
  SetLength(Result, Count);
end;

function SameBytes(const A, B: TBytes): Boolean;
begin
  if Length(A) <> Length(B) then
    Exit(False);
  for var I := 0 to High(A) do
    if A[I] <> B[I] then
      Exit(False);
  Result := True;
end;

// Bytes as text. What is not UTF-8 stays as `\377`, and makes Exact False.
function TextOf(const Bytes: TBytes; var Exact: Boolean): string;
const
  LongestCharacter = 4;
begin
  Result := TEncoding.UTF8.GetString(Bytes);
  if SameBytes(TEncoding.UTF8.GetBytes(Result), Bytes) then
    Exit;
  Exact := False;
  Result := '';
  var I := 0;
  while I < Length(Bytes) do
  begin
    // The shortest run of bytes that is text is one character
    var Size := 1;
    var Character: TBytes := Copy(Bytes, I, Size);
    while (Size < LongestCharacter) and (I + Size < Length(Bytes)) and
        not SameBytes(TEncoding.UTF8.GetBytes(TEncoding.UTF8.GetString(Character)), Character) do
    begin
      Inc(Size);
      Character := Copy(Bytes, I, Size);
    end;
    var Text := TEncoding.UTF8.GetString(Character);
    if SameBytes(TEncoding.UTF8.GetBytes(Text), Character) then
    begin
      Result := Result + Text;
      Inc(I, Size);
      Continue;
    end;
    var Value := Integer(Bytes[I]);
    Result := Result + '\' + IntToStr(Value shr 6) + IntToStr((Value shr 3) and 7) +
        IntToStr(Value and 7);
    Inc(I);
  end;
end;

// One line of /proc/self/mountinfo:
//   36 35 98:0 /root /target rw,noatime master:1 - ext4 /dev/sda1 rw,errors=continue
// Any number of fields (none here: `master:1`) stands before the `-`.
function MountOfLine(const Line: TBytes; out Mount: TMountInfo): Boolean;
const
  RootField = 3;
  TargetField = 4;
  OptionsField = 5;
begin
  Mount := Default(TMountInfo);
  var Fields := Split(Line, Ord(' '));
  var Dash := OptionsField + 1;
  while (Dash < Length(Fields)) and
      not ((Length(Fields[Dash]) = 1) and (Fields[Dash][0] = Ord('-'))) do
    Inc(Dash);
  if Dash + 3 >= Length(Fields) then
    Exit(False);
  Mount.IsExact := True;
  Mount.Root := TextOf(Unescape(Fields[RootField]), Mount.IsExact);
  Mount.Target := TextOf(Unescape(Fields[TargetField]), Mount.IsExact);
  Mount.Kind := TextOf(Unescape(Fields[Dash + 1]), Mount.IsExact);
  Mount.Source := TextOf(Unescape(Fields[Dash + 2]), Mount.IsExact);
  // The options of the mount, then those of the file system. Both begin with `ro` or `rw`
  Mount.Options := ['rw'];
  for var Part in [Fields[OptionsField], Fields[Dash + 3]] do
    for var Item in Split(Part, Ord(',')) do
    begin
      var Option := TextOf(Unescape(Item), Mount.IsExact);
      if Option = 'ro' then
        Mount.Options[0] := 'ro'
      else if (Option <> 'rw') and (Option <> '') then
      begin
        var Known := False;
        for var Other in Mount.Options do
          Known := Known or (Other = Option);
        if not Known then
          Mount.Options := Mount.Options + [Option];
      end;
    end;
  Result := True;
end;

class function TMounts.List: TArray<TMountInfo>;
begin
  RequireLinux('list the mounts');
  Result := nil;
  for var Line in Split(TFile.ReadAllBytes('/proc/self/mountinfo'), 10) do
  begin
    var Mount: TMountInfo;
    if MountOfLine(Line, Mount) then
      Result := Result + [Mount];
  end;
end;

class function TMounts.OverlayPath(const Path: string): string;
begin
  CheckText(Path, 'TMounts.OverlayPath', 'path');
  RequireLinux('escape a path for overlay');
  Result := '';
  for var C in Path do
  begin
    if (C = '\') or (C = ':') or (C = ',') then
      Result := Result + '\';
    Result := Result + C;
  end;
end;

{ TContainer }

class procedure TContainer.SwitchRoot(const NewRoot: string);
begin
  CheckText(NewRoot, 'TContainer.SwitchRoot', 'root');
  Puy.Containers.Native.SwitchRoot(NewRoot, GetEnvironmentVariable(AppMountsVar));
end;

class procedure TContainer.SetHostName(const Name: string);
const
  MaxName = 64;
begin
  CheckText(Name, 'TContainer.SetHostName', 'name');
  if TEncoding.UTF8.GetByteCount(Name) > MaxName then
    raise EArgumentException.Create(
      'TContainer.SetHostName: the name is longer than ' + IntToStr(MaxName) + ' bytes'
    );
  Puy.Containers.Native.SetHostName(Name);
end;

const
  AllReadWrite = [
    TFilePermission.fpOwnerRead,
    TFilePermission.fpOwnerWrite,
    TFilePermission.fpGroupRead,
    TFilePermission.fpGroupWrite,
    TFilePermission.fpOtherRead,
    TFilePermission.fpOtherWrite
  ];
  GroupReadWrite = [
    TFilePermission.fpOwnerRead,
    TFilePermission.fpOwnerWrite,
    TFilePermission.fpGroupRead,
    TFilePermission.fpGroupWrite
  ];

type
  // Reaches the protected conversion of TFileSystem
  TPermissionBits = class(TFileSystem)
  public
    class function Of_(const Permissions: TFilePermissions): Cardinal; static;
  end;

class function TPermissionBits.Of_(const Permissions: TFilePermissions): Cardinal;
begin
  Result := Cardinal(NativeOfPermissions(Permissions));
end;

procedure MakeDeviceFile(
  const Operation, Path: string;
  Block: Boolean;
  Major, Minor: Cardinal;
  const Permissions: TFilePermissions
);
  procedure CheckNumber(const Name: string; Value, Max: Cardinal);
  begin
    if Value > Max then
      raise EArgumentException.Create(
        Operation + ': the ' + Name + ' number ' + IntToStr(Int64(Value)) + ' is greater than ' +
            IntToStr(Int64(Max))
      );
  end;

begin
  CheckText(Path, Operation, 'path');
  // The bits that the kernel keeps of each
  CheckNumber('major', Major, 4095);
  CheckNumber('minor', Minor, 1048575);
  MakeDevice(Path, Block, Major, Minor, TPermissionBits.Of_(Permissions));
end;

class procedure TContainer.MakeCharDevice(const Path: string; Major, Minor: Cardinal);
begin
  MakeCharDevice(Path, Major, Minor, AllReadWrite);
end;

class procedure TContainer.MakeCharDevice(
  const Path: string;
  Major, Minor: Cardinal;
  const Permissions: TFilePermissions
);
begin
  MakeDeviceFile('TContainer.MakeCharDevice', Path, False, Major, Minor, Permissions);
end;

class procedure TContainer.MakeBlockDevice(const Path: string; Major, Minor: Cardinal);
begin
  MakeBlockDevice(Path, Major, Minor, GroupReadWrite);
end;

class procedure TContainer.MakeBlockDevice(
  const Path: string;
  Major, Minor: Cardinal;
  const Permissions: TFilePermissions
);
begin
  MakeDeviceFile('TContainer.MakeBlockDevice', Path, True, Major, Minor, Permissions);
end;

end.
