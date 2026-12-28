// The names of a directory held open, checked one part at a time (docs/spec/stdlib/
// System.SysUtils/DirectoryScope.md 5). The rules and the messages are those of the host's
// scopes, which are written in Rust (`fs/scope.rs` of puy-runtime-native).

type
  // Uses TFileSystem's protected checks.
  TScopeChecks = class(TFileSystem)
  public
    class procedure Name(const S: string; ForEntry, AnySeparator: Boolean); static;
    class procedure Owner(const UserId, GroupId: Int64); static;
    class function HostHandle(const Scope: IDirectoryScope): TScopeHandle; static;
  end;

  // A part of a name still to go through.
  TScopePart = record
    Name: string;
    // Which part of the name given it comes from, counted from 0.
    Origin: Integer;
    FromLink: Boolean;
  end;

class procedure TScopeChecks.Name(const S: string; ForEntry, AnySeparator: Boolean);
begin
  CheckScopeName(S, ForEntry, AnySeparator);
end;

class procedure TScopeChecks.Owner(const UserId, GroupId: Int64);
begin
  CheckOwnerId(UserId);
  CheckOwnerId(GroupId);
end;

class function TScopeChecks.HostHandle(const Scope: IDirectoryScope): TScopeHandle;
begin
  Result := HostScopeHandle(Scope);
end;

// What names an operation in an error: with its name in the directory.
function OnName(const Op, Name: string): string;
begin
  Result := Op + ' ''' + Name + '''';
end;

function ScopeError(const What, Reason: string; Kind: TIOErrorKind): EInOutError;
begin
  Result := EInOutError.Create('cannot ' + What + ': ' + Reason);
  Result.ErrorKind := Kind;
end;

// What the kind of the failure E says, or Other.
function ReasonOfKind(const Other: string; const E: EInOutError): string;
begin
  case E.ErrorKind of
    TIOErrorKind.ekNotFound: Result := 'file not found';
    TIOErrorKind.ekPermissionDenied: Result := 'permission denied';
    TIOErrorKind.ekIsDirectory: Result := 'is a directory';
    TIOErrorKind.ekAlreadyExists: Result := 'already exists';
  else
    Result := Other;
  end;
end;

// The failure E of the file system in the operation What. Its own message is not shown: it has
// the whole path, which stays out of the errors, and may be about a step of the lookup. Other is
// what it says for ekOther without that.
function ScopeFailure(const What, Other: string; const E: EInOutError): EInOutError;
begin
  Result := ScopeError(What, ReasonOfKind(Other, E), E.ErrorKind);
  Result.ErrorCode := E.ErrorCode;
end;

// Whether a part of a name is a device on Windows, with any extension and in any case.
function IsWindowsDevice(const Part: string): Boolean;
begin
  var Base := Part;
  var Dot := Pos('.', Base);
  if Dot > 0 then
    Base := Copy(Base, 1, Dot - 1);
  Base := UpperCase(Base.TrimRight);
  if (Base = 'CON') or (Base = 'PRN') or (Base = 'AUX') or (Base = 'NUL') or
      (Base = 'CONIN$') or (Base = 'CONOUT$') then
    Exit(True);
  Result := (Length(Base) = 4) and (Base.StartsWith('COM') or Base.StartsWith('LPT')) and
      (Pos(Base[4], '123456789¹²³') > 0);
end;

class function TCheckedScope.OddOnWindows(const Part: string): string;
begin
  if Pos(':', Part) > 0 then
    Result := 'contains ":"'
  else if Pos('\', Part) > 0 then
    Result := 'contains "\"'
  else if Part.EndsWith('.') or Part.EndsWith(' ') then
    Result := 'contains a part that ends with "." or a space'
  else if IsWindowsDevice(Part) then
    Result := 'contains a device name of Windows'
  else
    Result := '';
end;

class function TCheckedScope.EscapeReason(const E: EInOutError): string;
const
  NameEnd = ''': ';
begin
  Result := E.Message;
  var At := Pos(NameEnd, Result);
  if At > 0 then
    Result := Copy(Result, At + Length(NameEnd), MaxInt);
end;

// What an ekOther of FS says: the host's messages end with the words of the OS, after the path.
function ReasonIn(const FS: IFileSystem; const E: EInOutError): string;
const
  PathEnd = ''': ';
begin
  Result := 'the file system refused';
  if FS <> TFileSystem.Host then
    Exit;
  for var I := Length(E.Message) - Length(PathEnd) downto 1 do
    if Copy(E.Message, I, Length(PathEnd)) = PathEnd then
      Exit(Copy(E.Message, I + Length(PathEnd), MaxInt));
end;

constructor TCheckedScope.Create(const FS: IFileSystem; const Path: string; Links: TScopeLinks);
begin
  inherited Create;
  FFS := FS;
  FLinks := Links;
  FAnySeparator := OnWindows or (FS <> TFileSystem.Host);
  FBase := Path;
  while (FBase <> '') and
      (IsDelim(FBase[Length(FBase)]) or (FAnySeparator and (FBase[Length(FBase)] = '\'))) do
    SetLength(FBase, Length(FBase) - 1);
end;

class function TCheckedScope.OpenIn(
  const FS: IFileSystem;
  const Path: string;
  Links: TScopeLinks
): IDirectoryScope;
begin
  var Scopes: IFileSystemScopes;
  if Supports(FS, IFileSystemScopes, Scopes) then
    try
      Exit(Scopes.OpenScope(Path, Links));
    except
      on ENotSupportedException do
      begin
        // Checked then; without any file system GetInfo raises it again
      end;
    end;
  var What := OnName('open directory', Path);
  var Kind: TFileKind;
  // Neither the working directory nor a link on the way decides later where it is
  var Base := Path;
  try
    Kind := FS.GetInfo(Path, True).Kind;
    try
      Base := FS.Canonicalize(Path);
    except
      on ENotSupportedException do
      begin
        // As given then
      end;
    end;
  except
    on E: EInOutError do
      raise ScopeFailure(What, ReasonIn(FS, E), E);
  end;
  if Kind <> TFileKind.fkDirectory then
    raise ScopeError(What, 'not a directory', TIOErrorKind.ekOther);
  Result := TCheckedScope.Create(FS, Base, Links);
end;

class function TCheckedScope.OpenInUse(
  const Path: string;
  Links: TScopeLinks
): IDirectoryScope;
begin
  var FS := TFileSystem.Installed;
  if FS = nil then
    FS := TFileSystem.Host;
  Result := OpenIn(FS, Path, Links);
end;

function TCheckedScope.Below(const Path: string): IDirectoryScope;
begin
  Result := TCheckedScope.Create(FFS, Path, FLinks);
end;

function TCheckedScope.WithLinks(ALinks: TScopeLinks): IDirectoryScope;
begin
  CheckOpen;
  var Path := PathOf(nil, 0);
  // The file system may hold it open itself under another rule (the host's of Windows and WASI)
  if FLinks = TScopeLinks.FollowOutside then
    Result := OpenIn(FFS, Path, ALinks)
  else
    Result := TCheckedScope.Create(FFS, Path, ALinks);
end;

// The parts of a name or of the target of a link, without the empty ones.
function TCheckedScope.SplitName(const Name: string): TArray<string>;
begin
  if FAnySeparator then
    Result := Name.Split(['/', '\'])
  else
    Result := Name.Split(['/']);
  var Count := 0;
  for var I := 0 to High(Result) do
    if Result[I] <> '' then
    begin
      Result[Count] := Result[I];
      Inc(Count);
    end;
  SetLength(Result, Count);
end;

function TCheckedScope.IsRooted(const Name: string): Boolean;
begin
  Result := (Name <> '') and (IsDelim(Name[1]) or (FAnySeparator and (Name[1] = '\')));
end;

// The path of the first Count of Parts in the directory.
function TCheckedScope.PathOf(const Parts: TArray<string>; Count: Integer): string;
begin
  Result := FBase;
  for var I := 0 to Count - 1 do
    Result := Result + '/' + Parts[I];
  // The base is '' for the root, and the drive alone for the root of one
  if (Count = 0) and ((Result = '') or Result.EndsWith(':')) then
    Result := Result + '/';
end;

function OddName(const What, Part: string): EInOutError;
begin
  Result := ScopeError(
    What,
    '''' + Part + ''' is not a file name on Windows',
    TIOErrorKind.ekPathEscapes
  );
end;

// The path for the file system to follow by itself, under FollowOutside.
function TCheckedScope.PathOutside(const What, Name: string): string;
begin
  var Parts := SplitName(Name);
  var Count := 0;
  for var Part in Parts do
  begin
    if Part = '..' then
      raise ScopeError(What, 'the name contains ''..''', TIOErrorKind.ekPathEscapes);
    if Part = '.' then
      Continue;
    if OnWindows and (OddOnWindows(Part) <> '') then
      raise OddName(What, Part);
    Parts[Count] := Part;
    Inc(Count);
  end;
  Result := PathOf(Parts, Count);
  // `x/.` is the directory x, which the file system may not know
  if (Count > 0) and (Parts[High(Parts)] = '.') and
      (FFS.GetInfo(Result, True).Kind <> TFileKind.fkDirectory) then
    raise ScopeError(What, 'not a directory', TIOErrorKind.ekOther);
end;

// The path that Name leads to in the operation What, with no `..` and no link in it but a last
// part that is itself one (Last keeps it). What the last part names may be missing. With
// slCreate, it is a directory, created with those missing on the way.
function TCheckedScope.Resolve(const What, Name: string; Last: TScopeLast): string;
const
  // As many as Linux follows for one path
  MaxLinks = 40;
var
  Given, Reached: TArray<string>;
  // The next one last
  Left: TArray<TScopePart>;
  LeftCount, Count, Followed: Integer;

  // The error of the name given up to its part Origin.
  function Escape(Origin: Integer; const Reason: string): EInOutError;
  begin
    var UpTo := Given[0];
    for var I := 1 to Origin do
      UpTo := UpTo + '/' + Given[I];
    Result := ScopeError(What, '''' + UpTo + ''' ' + Reason, TIOErrorKind.ekPathEscapes);
  end;

  procedure Push(const Text: string; Origin: Integer; FromLink: Boolean);
  begin
    if LeftCount = Length(Left) then
      SetLength(Left, LeftCount * 2 + 8);
    Left[LeftCount].Name := Text;
    Left[LeftCount].Origin := Origin;
    Left[LeftCount].FromLink := FromLink;
    Inc(LeftCount);
  end;

  // Goes on where the link Part at Path points.
  procedure Follow(const Part: TScopePart; const Path: string);
  begin
    var Links: IFileSystemLinks;
    if (FLinks = TScopeLinks.NoLinks) or not Supports(FFS, IFileSystemLinks, Links) then
      raise Escape(Part.Origin, 'is a symbolic link');
    var Target := Links.ReadLink(Path);
    if IsRooted(Target) then
      raise Escape(Part.Origin, 'leads out of the directory');
    Inc(Followed);
    if Followed > MaxLinks then
      raise ScopeError(What, 'too many symbolic links', TIOErrorKind.ekOther);
    var Parts := SplitName(Target);
    for var I := High(Parts) downto 0 do
      Push(Parts[I], Part.Origin, True);
  end;

begin
  if IsRooted(Name) then
    raise ScopeError(
      What,
      '''' + Name + ''' is an absolute path',
      TIOErrorKind.ekPathEscapes
    );
  if FLinks = TScopeLinks.FollowOutside then
  begin
    Result := PathOutside(What, Name);
    if Last = TScopeLast.slCreate then
      FFS.CreateDirectory(Result, True);
    Exit;
  end;
  Left := nil;
  LeftCount := 0;
  Reached := nil;
  Count := 0;
  Followed := 0;
  Given := SplitName(Name);
  for var I := High(Given) downto 0 do
    Push(Given[I], I, False);
  while LeftCount > 0 do
  begin
    Dec(LeftCount);
    var Part := Left[LeftCount];
    if Part.Name = '.' then
      Continue;
    if Part.Name = '..' then
    begin
      if Count = 0 then
        raise Escape(Part.Origin, 'leads out of the directory');
      Dec(Count);
      Continue;
    end;
    if OnWindows and (OddOnWindows(Part.Name) <> '') then
    begin
      if Part.FromLink then
        raise Escape(Part.Origin, 'leads out of the directory');
      raise OddName(What, Part.Name);
    end;
    if Count = Length(Reached) then
      SetLength(Reached, Count * 2 + 8);
    Reached[Count] := Part.Name;
    var Path := PathOf(Reached, Count + 1);
    var IsLast := LeftCount = 0;
    if IsLast and (Last = TScopeLast.slKeep) then
      Exit(Path);
    var Kind := TFileKind.fkDirectory;
    try
      Kind := FFS.GetInfo(Path, False).Kind;
    except
      on E: EInOutError do
      begin
        if E.ErrorKind <> TIOErrorKind.ekNotFound then
          raise;
        if IsLast and (Last = TScopeLast.slFollow) then
          Exit(Path);
        if Last <> TScopeLast.slCreate then
          raise;
        // A link that points to nothing is there already
        if Part.FromLink then
          raise ScopeError(What, 'already exists', TIOErrorKind.ekAlreadyExists);
        FFS.CreateDirectory(Path, False);
      end;
    end;
    if Kind = TFileKind.fkSymLink then
      Follow(Part, Path)
    else if Kind = TFileKind.fkDirectory then
      Inc(Count)
    else if not IsLast then
      raise ScopeError(What, 'not a directory', TIOErrorKind.ekOther)
    else if Last = TScopeLast.slCreate then
      raise ScopeError(What, 'already exists', TIOErrorKind.ekAlreadyExists)
    else
      Exit(Path);
  end;
  Result := PathOf(Reached, Count);
end;

function TCheckedScope.ReasonOf(const E: EInOutError): string;
begin
  Result := ReasonIn(FFS, E);
end;

procedure TCheckedScope.CheckOpen;
begin
  if FFS = nil then
    raise EInvalidOperation.Create('the directory is closed');
end;

// Does Work on the path that Name leads to; What names the operation in the errors.
procedure TCheckedScope.Perform(
  const What, Name: string;
  Last: TScopeLast;
  const Work: TScopeWork
);
begin
  CheckOpen;
  try
    Work(Resolve(What, Name, Last));
  except
    on E: EInOutError do
    begin
      // One of the lookup's own
      if E.Message.StartsWith('cannot ' + What + ': ') then
        raise;
      raise ScopeFailure(What, ReasonOf(E), E);
    end;
    // With the name in the directory here too
    on E: ENotSupportedException do
    begin
      var Failure := ENotSupportedException.Create('cannot ' + What + ': not supported');
      Failure.ErrorKind := E.ErrorKind;
      raise Failure;
    end;
  end;
end;

// How far an operation that may be about a link itself goes.
function LastOf(FollowLink: Boolean): TScopeLast;
begin
  if FollowLink then
    Result := TScopeLast.slFollow
  else
    Result := TScopeLast.slKeep;
end;

// The ENotSupportedException of a file system without the interface that What needs.
function ScopeCannot(const What: string): ENotSupportedException;
begin
  Result := ENotSupportedException.Create('the installed file system cannot ' + What);
  Result.ErrorKind := TIOErrorKind.ekUnsupported;
end;

function TCheckedScope.PermissionsFor(const What: string): IFileSystemPermissions;
begin
  CheckOpen;
  if not Supports(FFS, IFileSystemPermissions, Result) then
    raise ScopeCannot(What);
end;

function TCheckedScope.LinksFor(const What: string): IFileSystemLinks;
begin
  CheckOpen;
  if not Supports(FFS, IFileSystemLinks, Result) then
    raise ScopeCannot(What);
end;

function TCheckedScope.OpenFile(const Name: string; Mode: TFileOpenMode): IFileHandle;
begin
  TScopeChecks.Name(Name, False, FAnySeparator);
  var Op := 'open file';
  if Mode >= TFileOpenMode.omCreate then
    Op := 'create file';
  var F: IFileHandle := nil;
  Perform(
    OnName(Op, Name),
    Name,
    LastOf(Mode <> TFileOpenMode.omCreateNew),
    procedure(const Path: string)
    begin
      F := FFS.OpenFile(Path, Mode);
    end
  );
  Result := F;
end;

function TCheckedScope.CreateNewFile(
  const Name: string;
  const Permissions: TFilePermissions
): IFileHandle;
begin
  TScopeChecks.Name(Name, False, FAnySeparator);
  var What := OnName('create file', Name);
  var FS := PermissionsFor(What);
  var F: IFileHandle := nil;
  Perform(
    What,
    Name,
    TScopeLast.slKeep,
    procedure(const Path: string)
    begin
      F := FS.CreateNewFile(Path, Permissions);
    end
  );
  Result := F;
end;

function TCheckedScope.OpenScope(const Name: string): IDirectoryScope;
begin
  TScopeChecks.Name(Name, False, FAnySeparator);
  var What := OnName('open directory', Name);
  var Scope: IDirectoryScope := nil;
  Perform(
    What,
    Name,
    TScopeLast.slFollow,
    procedure(const Path: string)
    begin
      if FFS.GetInfo(Path, True).Kind <> TFileKind.fkDirectory then
        raise ScopeError(What, 'not a directory', TIOErrorKind.ekOther);
      Scope := Below(Path);
    end
  );
  Result := Scope;
end;

function TCheckedScope.GetInfo(const Name: string; FollowLink: Boolean): TFileSystemInfo;
begin
  TScopeChecks.Name(Name, False, FAnySeparator);
  var Info := Default(TFileSystemInfo);
  Perform(
    OnName('read the attributes of', Name),
    Name,
    LastOf(FollowLink),
    procedure(const Path: string)
    begin
      // What was followed so far is not a link any more, but under FollowOutside
      Info := FFS.GetInfo(Path, FollowLink and (FLinks = TScopeLinks.FollowOutside));
    end
  );
  Result := Info;
end;

function TCheckedScope.ListDirectory(const Name: string): TArray<TFileSystemEntry>;
begin
  TScopeChecks.Name(Name, False, FAnySeparator);
  var Entries: TArray<TFileSystemEntry> := nil;
  Perform(
    OnName('list directory', Name),
    Name,
    TScopeLast.slFollow,
    procedure(const Path: string)
    begin
      Entries := FFS.ListDirectory(Path);
    end
  );
  Result := Entries;
end;

procedure TCheckedScope.CreateDirectory(const Name: string; Recursive: Boolean);
begin
  TScopeChecks.Name(Name, False, FAnySeparator);
  var Last := TScopeLast.slKeep;
  if Recursive then
    Last := TScopeLast.slCreate;
  Perform(
    OnName('create directory', Name),
    Name,
    Last,
    procedure(const Path: string)
    begin
      if not Recursive then
        FFS.CreateDirectory(Path, False);
    end
  );
end;

procedure TCheckedScope.CreateNewDirectory(
  const Name: string;
  const Permissions: TFilePermissions
);
begin
  TScopeChecks.Name(Name, False, FAnySeparator);
  var What := OnName('create directory', Name);
  var FS := PermissionsFor(What);
  Perform(
    What,
    Name,
    TScopeLast.slKeep,
    procedure(const Path: string)
    begin
      FS.CreateNewDirectory(Path, Permissions);
    end
  );
end;

procedure TCheckedScope.RemoveDirectory(const Name: string);
begin
  TScopeChecks.Name(Name, True, FAnySeparator);
  Perform(
    OnName('delete directory', Name),
    Name,
    TScopeLast.slKeep,
    procedure(const Path: string)
    begin
      FFS.RemoveDirectory(Path);
    end
  );
end;

procedure TCheckedScope.RemoveFile(const Name: string);
begin
  TScopeChecks.Name(Name, True, FAnySeparator);
  Perform(
    OnName('delete file', Name),
    Name,
    TScopeLast.slKeep,
    procedure(const Path: string)
    begin
      FFS.RemoveFile(Path);
    end
  );
end;

procedure TCheckedScope.Rename(const OldName, NewName: string);
begin
  TScopeChecks.Name(OldName, True, FAnySeparator);
  TScopeChecks.Name(NewName, True, FAnySeparator);
  var What := OnName('move', OldName) + ' to ''' + NewName + '''';
  Perform(
    What,
    OldName,
    TScopeLast.slKeep,
    procedure(const Path: string)
    begin
      FFS.Rename(Path, Resolve(What, NewName, TScopeLast.slKeep));
    end
  );
end;

procedure TCheckedScope.SetTime(const Name: string; Kind: TFileTimeKind; const Nanos: Int64);
begin
  TScopeChecks.Name(Name, False, FAnySeparator);
  Perform(
    OnName('set the time of', Name),
    Name,
    TScopeLast.slFollow,
    procedure(const Path: string)
    begin
      FFS.SetTime(Path, Kind, Nanos);
    end
  );
end;

procedure TCheckedScope.SetPermissions(const Name: string; const Permissions: TFilePermissions);
begin
  TScopeChecks.Name(Name, False, FAnySeparator);
  var What := OnName('set the permissions of', Name);
  var FS := PermissionsFor(What);
  Perform(
    What,
    Name,
    TScopeLast.slFollow,
    procedure(const Path: string)
    begin
      FS.SetPermissions(Path, Permissions);
    end
  );
end;

procedure TCheckedScope.SetOwner(
  const Name: string;
  const UserId, GroupId: Int64;
  FollowLink: Boolean
);
begin
  TScopeChecks.Name(Name, False, FAnySeparator);
  TScopeChecks.Owner(UserId, GroupId);
  var What := OnName('set the owner of', Name);
  var FS := PermissionsFor(What);
  Perform(
    What,
    Name,
    LastOf(FollowLink),
    procedure(const Path: string)
    begin
      FS.SetOwner(Path, UserId, GroupId, FollowLink and (FLinks = TScopeLinks.FollowOutside));
    end
  );
end;

procedure TCheckedScope.CreateSymLink(const Name, Target: string);
begin
  TScopeChecks.Name(Name, False, FAnySeparator);
  var What := OnName('create link', Name);
  var FS := LinksFor(What);
  Perform(
    What,
    Name,
    TScopeLast.slKeep,
    procedure(const Path: string)
    begin
      FS.CreateSymLink(Path, Target);
    end
  );
end;

function TCheckedScope.ReadLink(const Name: string): string;
begin
  TScopeChecks.Name(Name, False, FAnySeparator);
  var What := OnName('read link', Name);
  var FS := LinksFor(What);
  var Target := '';
  Perform(
    What,
    Name,
    TScopeLast.slKeep,
    procedure(const Path: string)
    begin
      if FFS.GetInfo(Path, False).Kind <> TFileKind.fkSymLink then
        raise ScopeError(What, 'not a symbolic link', TIOErrorKind.ekOther);
      Target := FS.ReadLink(Path);
    end
  );
  Result := Target;
end;

procedure TCheckedScope.CreateHardLink(const Name, Target: string);
begin
  TScopeChecks.Name(Name, True, FAnySeparator);
  TScopeChecks.Name(Target, True, FAnySeparator);
  var What := OnName('create hard link', Name) + ' to ''' + Target + '''';
  var FS := LinksFor(What);
  Perform(
    What,
    Name,
    TScopeLast.slKeep,
    procedure(const Path: string)
    begin
      FS.CreateHardLink(Path, Resolve(What, Target, TScopeLast.slKeep));
    end
  );
end;

function TCheckedScope.IsRaceFree: Boolean;
begin
  // Without links, a checked name stays in the directory whatever is there by then
  Result := (FLinks <> TScopeLinks.FollowOutside) and (FFS = TFileSystem.Host) and
      not System.IOUtils.Native.HasLinks;
end;

procedure TCheckedScope.Close;
begin
  FFS := nil;
end;

type
  // A directory whose entries TScopeTree is deleting.
  TTreeLevel = record
    Name: string;
    // nil while it is closed.
    Scope: IDirectoryScope;
    Info: TFileSystemInfo;
    IsMount: Boolean;
    // Those from Next on are still to be deleted.
    Entries: TArray<TFileSystemEntry>;
    Next: Integer;
    // Whether something in it stays.
    Keeps: Boolean;
  end;

  // The deletion of a tree by the operations of IDirectoryScope (docs/design/directory-scope.md
  // 5), as the host does it (`fs/scope/tree.rs` of puy-runtime-native): each entry from the open
  // directory it is in, going on after a failure.
  TScopeTree = class(TRefObject)
  private
    // The directory that the tree is in.
    FBase: IDirectoryScope;
    FBaseInfo: TFileSystemInfo;
    // What names the whole operation in the errors, and the tree.
    FWhat: string;
    FShown: string;
    FCrossMounts: Boolean;
    // What names the operation of a scope that is going on.
    FStep: string;
    // From the tree itself down.
    FLevels: TArray<TTreeLevel>;
    FCount: Integer;
    // The first failure, if FHasFailed.
    FHasFailed: Boolean;
    FReason: string;
    FKind: TIOErrorKind;
    FCode: Integer;
    function Enter(
      const Parent: IDirectoryScope;
      const Name: string;
      out Info: TFileSystemInfo
    ): IDirectoryScope;
    function Current: IDirectoryScope;
    procedure Reopen;
    procedure Push(
      const Name: string;
      const Scope: IDirectoryScope;
      const Info: TFileSystemInfo;
      IsMount: Boolean
    );
    procedure DeleteEntry(const Name: string; Kind: TFileKind);
    procedure Leave;
    function PathOf(const Name: string): string;
    procedure Fail(const Reason: string; Kind: TIOErrorKind; Code: Integer);
    procedure Keep(const Name: string; const E: EInOutError);
    procedure KeepMount(const Name: string);
  public
    constructor Create(
      const Base: IDirectoryScope;
      const What, Shown: string;
      CrossMounts: Boolean
    );
    procedure Run(const Name: string);
  end;

const
  // The directories of a tree that stay open, the last ones. Going back further opens them again.
  KeptOpen = 16;

// What E, a failure of the operation What of a scope, says after the name of that.
function ReasonAfter(const What: string; const E: EInOutError): string;
begin
  var Start := 'cannot ' + What + ': ';
  if E.Message.StartsWith(Start) then
    Result := Copy(E.Message, Length(Start) + 1, MaxInt)
  else
    // In the words of the program, which may show a path
    Result := ReasonOfKind('the file system refused', E);
end;

// The failure E of the operation Step of a scope as one of What.
function FailureAs(const What, Step: string; const E: EInOutError): EInOutError;
begin
  Result := ScopeError(What, ReasonAfter(Step, E), E.ErrorKind);
  Result.ErrorCode := E.ErrorCode;
end;

// Whether both are the same directory, as far as the file system tells.
function IsSameDirectory(const A, B: TFileSystemInfo): Boolean;
begin
  Result := not (A.HasIdentity and B.HasIdentity) or
      ((A.Device = B.Device) and (A.Inode = B.Inode));
end;

constructor TScopeTree.Create(
  const Base: IDirectoryScope;
  const What, Shown: string;
  CrossMounts: Boolean
);
begin
  inherited Create;
  FBase := Base;
  FBaseInfo := Base.GetInfo('.', True);
  FWhat := What;
  FShown := Shown;
  FCrossMounts := CrossMounts;
end;

// Opens the directory Name in Parent, itself; nil if there is something else.
function TScopeTree.Enter(
  const Parent: IDirectoryScope;
  const Name: string;
  out Info: TFileSystemInfo
): IDirectoryScope;
begin
  FStep := OnName('read the attributes of', Name);
  Info := Parent.GetInfo(Name, False);
  if Info.Kind <> TFileKind.fkDirectory then
    Exit(nil);
  FStep := OnName('open directory', Name);
  try
    Result := Parent.OpenScope(Name);
  except
    on E: EInOutError do
      // A link by now
      if E.ErrorKind = TIOErrorKind.ekPathEscapes then
        Exit(nil)
      else
        raise;
  end;
  // A link that the scope followed
  FStep := OnName('read the attributes of', '.');
  var IsSame := False;
  try
    IsSame := IsSameDirectory(Info, Result.GetInfo('.', True));
  finally
    if not IsSame then
      Result.Close;
  end;
  if not IsSame then
    Result := nil;
end;

// The directory of the last level, which must be open.
function TScopeTree.Current: IDirectoryScope;
begin
  if FCount = 0 then
    Result := FBase
  else
    Result := FLevels[FCount - 1].Scope;
end;

// Goes to the directory of the last level again if it was closed.
procedure TScopeTree.Reopen;
begin
  if (FCount = 0) or (FLevels[FCount - 1].Scope <> nil) then
    Exit;
  var Parent := FBase;
  for var I := 0 to FCount - 1 do
  begin
    var Info: TFileSystemInfo;
    var Scope: IDirectoryScope := nil;
    try
      Scope := Enter(Parent, FLevels[I].Name, Info);
    finally
      if (I > 0) and (I <= FCount - KeptOpen) then
        Parent.Close;
    end;
    if (Scope <> nil) and not IsSameDirectory(Info, FLevels[I].Info) then
    begin
      Scope.Close;
      Scope := nil;
    end;
    if Scope = nil then
    begin
      FStep := FWhat;
      raise ScopeError(FWhat, 'another program is changing it', TIOErrorKind.ekOther);
    end;
    if I >= FCount - KeptOpen then
    begin
      // Left by a try that got only so far
      if FLevels[I].Scope <> nil then
        FLevels[I].Scope.Close;
      FLevels[I].Scope := Scope;
    end;
    Parent := Scope;
  end;
end;

procedure TScopeTree.Push(
  const Name: string;
  const Scope: IDirectoryScope;
  const Info: TFileSystemInfo;
  IsMount: Boolean
);
begin
  if FCount = Length(FLevels) then
    SetLength(FLevels, FCount * 2 + 8);
  FLevels[FCount] := Default(TTreeLevel);
  FLevels[FCount].Name := Name;
  FLevels[FCount].Scope := Scope;
  FLevels[FCount].Info := Info;
  FLevels[FCount].IsMount := IsMount;
  Inc(FCount);
  var Far := FCount - KeptOpen - 1;
  if (Far >= 0) and (FLevels[Far].Scope <> nil) then
  begin
    FLevels[Far].Scope.Close;
    FLevels[Far].Scope := nil;
  end;
end;

// The path to show of the entry Name of the last level, or of that itself for ''.
function TScopeTree.PathOf(const Name: string): string;
begin
  Result := FShown;
  // The first level is the tree itself
  if FCount = 0 then
    Exit;
  for var I := 1 to FCount - 1 do
    Result := Result + '/' + FLevels[I].Name;
  if Name <> '' then
    Result := Result + '/' + Name;
end;

// Notes that something in the last level stays, and why if it is the first.
procedure TScopeTree.Fail(const Reason: string; Kind: TIOErrorKind; Code: Integer);
begin
  if FCount > 0 then
    FLevels[FCount - 1].Keeps := True;
  if FHasFailed then
    Exit;
  FHasFailed := True;
  FReason := Reason;
  FKind := Kind;
  FCode := Code;
end;

// Notes that the entry Name of the last level (that itself for '') stays because of E.
procedure TScopeTree.Keep(const Name: string; const E: EInOutError);
begin
  var Reason := ReasonAfter(FStep, E);
  var Path := PathOf(Name);
  if Path <> FShown then
    Reason := '''' + Path + ''': ' + Reason;
  Fail(Reason, E.ErrorKind, E.ErrorCode);
end;

procedure TScopeTree.KeepMount(const Name: string);
begin
  Fail('''' + PathOf(Name) + ''' is a mount point', TIOErrorKind.ekOther, 0);
end;

// Deletes the entry Name of the last level (or the tree itself), or goes into it.
procedure TScopeTree.DeleteEntry(const Name: string; Kind: TFileKind);
begin
  var BecameDirectory := False;
  // What the failure is about, once it is entered
  var Failed := Name;
  try
    var Parent := Current;
    if Kind = TFileKind.fkDirectory then
    begin
      var Info: TFileSystemInfo;
      var Scope := Enter(Parent, Name, Info);
      if Scope <> nil then
      begin
        var Above := FBaseInfo;
        if FCount > 0 then
          Above := FLevels[FCount - 1].Info;
        // A part of the same disk mounted there is not told apart by this
        var IsMount := Info.HasIdentity and Above.HasIdentity and (Info.Device <> Above.Device);
        if IsMount and not FCrossMounts then
        begin
          Scope.Close;
          KeepMount(Name);
          Exit;
        end;
        Push(Name, Scope, Info, IsMount);
        Failed := '';
        FStep := OnName('list directory', '.');
        FLevels[FCount - 1].Entries := Scope.ListDirectory('.');
        Exit;
      end;
    end;
    FStep := OnName('delete file', Name);
    try
      Parent.RemoveFile(Name);
    except
      on E: EInOutError do
      begin
        // One that took the place of a file after the listing; tried only once
        BecameDirectory := (E.ErrorKind = TIOErrorKind.ekIsDirectory) and
            (Kind <> TFileKind.fkDirectory);
        if not BecameDirectory then
          raise;
      end;
    end;
  except
    on E: EInOutError do
      // Everything but the tree itself may be gone by now
      if (E.ErrorKind <> TIOErrorKind.ekNotFound) or (FCount = 0) then
        Keep(Failed, E);
  end;
  if BecameDirectory then
    DeleteEntry(Name, TFileKind.fkDirectory);
end;

// Ends the last level, whose entries are all done, and deletes the directory itself.
procedure TScopeTree.Leave;
begin
  Dec(FCount);
  var Last := FLevels[FCount];
  FLevels[FCount] := Default(TTreeLevel);
  // Some file systems delete a directory only when it is closed
  if Last.Scope <> nil then
    Last.Scope.Close;
  // What is above a mount or a failure stays too
  if Last.Keeps and (FCount > 0) then
    FLevels[FCount - 1].Keeps := True;
  if Last.IsMount and not Last.Keeps then
    KeepMount(Last.Name);
  try
    Reopen;
  except
    on E: EInOutError do
    begin
      // That level cannot be reached any more, which is no failure if somebody deleted it
      FLevels[FCount - 1].Next := Length(FLevels[FCount - 1].Entries);
      if E.ErrorKind <> TIOErrorKind.ekNotFound then
        Keep('', E);
      Exit;
    end;
  end;
  if Last.Keeps or Last.IsMount then
    Exit;
  try
    FStep := OnName('delete directory', Last.Name);
    Current.RemoveDirectory(Last.Name);
  except
    on E: EInOutError do
      if E.ErrorKind <> TIOErrorKind.ekNotFound then
        Keep(Last.Name, E);
  end;
end;

procedure TScopeTree.Run(const Name: string);
begin
  try
    DeleteEntry(Name, TFileKind.fkDirectory);
    while FCount > 0 do
    begin
      var Last := FCount - 1;
      var Next := FLevels[Last].Next;
      if Next = Length(FLevels[Last].Entries) then
      begin
        Leave;
        Continue;
      end;
      FLevels[Last].Next := Next + 1;
      var Entry := FLevels[Last].Entries[Next];
      DeleteEntry(Entry.Name, Entry.Kind);
    end;
  finally
    for var I := 0 to FCount - 1 do
      if FLevels[I].Scope <> nil then
        FLevels[I].Scope.Close;
  end;
  if not FHasFailed then
    Exit;
  var Failure := ScopeError(FWhat, FReason, FKind);
  Failure.ErrorCode := FCode;
  raise Failure;
end;

class procedure TCheckedScope.DeleteTreeIn(
  const Scope: IDirectoryScope;
  const Name: string;
  Links: TScopeLinks;
  CrossMounts: Boolean
);
begin
  var Host := TScopeChecks.HostHandle(Scope);
  if Host <> nil then
  begin
    TScopeChecks.Name(Name, True, False);
    var Tree := Host.DeleteTree(Name, CrossMounts);
    while not Tree.Step do
    begin
      // Between two steps the deletion can be canceled
    end;
    Exit;
  end;
  var Checked: TCheckedScope := nil;
  if Scope is TCheckedScope then
    Checked := Scope as TCheckedScope;
  if (Checked <> nil) and (Links = TScopeLinks.FollowOutside) then
  begin
    // The links are not to be trusted here either
    var Inside := Checked.WithLinks(TScopeLinks.InsideOnly);
    try
      DeleteTreeIn(Inside, Name, TScopeLinks.InsideOnly, CrossMounts);
    finally
      Inside.Close;
    end;
    Exit;
  end;

  // `\` separates parts for a file system of a program, which may take it so
  var AnySeparator := (Checked = nil) or Checked.FAnySeparator;
  TScopeChecks.Name(Name, True, AnySeparator);
  var What := OnName('delete tree', Name);
  var Delims: string := '/';
  if AnySeparator then
    Delims := '/\';
  if Pos(Name[1], Delims) > 0 then
    raise ScopeError(What, '''' + Name + ''' is an absolute path', TIOErrorKind.ekPathEscapes);
  // The last part, without the separators after it, and the directory it is in
  var Last := Length(Name);
  while Pos(Name[Last], Delims) > 0 do
    Dec(Last);
  var Shown := Copy(Name, 1, Last);
  var Start := LastDelimiter(Delims, Shown);
  var ParentName: string := '.';
  if Start > 0 then
    ParentName := Copy(Shown, 1, Start);

  var Base: IDirectoryScope;
  var Step := '';
  try
    // A scope written by a program can only be asked: there no link is gone through at all
    if Links = TScopeLinks.FollowOutside then
      for var I := 2 to Start do
        if (Pos(Shown[I], Delims) > 0) and (Pos(Shown[I - 1], Delims) = 0) then
        begin
          var UpTo := Copy(Shown, 1, I - 1);
          Step := OnName('read the attributes of', UpTo);
          if Scope.GetInfo(UpTo, False).Kind = TFileKind.fkSymLink then
          begin
            Step := What;
            raise ScopeError(
              What,
              '''' + UpTo + ''' is a symbolic link',
              TIOErrorKind.ekPathEscapes
            );
          end;
        end;
    Step := OnName('open directory', ParentName);
    Base := Scope.OpenScope(ParentName);
  except
    on E: EInOutError do
      raise FailureAs(What, Step, E);
  end;
  Step := OnName('read the attributes of', '.');
  try
    // From here on not even a link to a place inside is gone through
    if Base is TCheckedScope then
    begin
      var Strict := (Base as TCheckedScope).WithLinks(TScopeLinks.NoLinks);
      Base.Close;
      Base := Strict;
    end;
    var Tree: TScopeTree;
    try
      Tree := TScopeTree.Create(Base, What, Shown, CrossMounts);
    except
      on E: EInOutError do
        raise FailureAs(What, Step, E);
    end;
    Tree.Run(Copy(Shown, Start + 1, MaxInt));
  finally
    Base.Close;
  end;
end;
