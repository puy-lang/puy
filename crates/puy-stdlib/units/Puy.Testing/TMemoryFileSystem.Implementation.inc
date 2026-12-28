// ===== The in-memory file system (docs/spec/stdlib/Puy.Testing/README.md chapter 7) =====

type
  // Each handle keeps the node alive, even after its directory entry is removed.
  TMemoryFile = class(TRefObject, IFileHandle)
  private
    FNode: TMemoryFileSystem.TNode;
    FPath: string;
    FMode: TFileOpenMode;
    // From CreateNewFile: no permissions bind this handle, not even those set later.
    FCreated: Boolean;
    FPosition: Int64;
    procedure CheckOpen;
    procedure CheckWrite;
  public
    constructor Create(Node: TMemoryFileSystem.TNode; const Path: string; Mode: TFileOpenMode);
    function Read(Count: Integer): TArray<Byte>;
    procedure Write(const Bytes: TArray<Byte>; Offset, Count: Integer);
    function Seek(const Offset: Int64; Origin: TFileSeekOrigin): Int64;
    function GetSize: Int64;
    procedure SetSize(const Size: Int64);
    procedure Flush;
    procedure Close;
  end;

  // The lock of a file. As a handle, it keeps the node alive.
  TMemoryLock = class(TRefObject, IFileLock)
  private
    FNode: TMemoryFileSystem.TNode;
    FShared: Boolean;
  public
    constructor Create(Node: TMemoryFileSystem.TNode; Shared: Boolean);
    destructor Destroy; override;
    procedure Release;
  end;

const
  // Without any of these a file is read-only, as on Unix.
  AllWrite = [
    TFilePermission.fpOwnerWrite,
    TFilePermission.fpGroupWrite,
    TFilePermission.fpOtherWrite
  ];

type
  // Uses TFileSystem's protected check.
  TMemoryOwners = class(TFileSystem)
  public
    class procedure Check(const Id: Int64); static;
  end;

class procedure TMemoryOwners.Check(const Id: Int64);
begin
  CheckOwnerId(Id);
end;

function MemoryFileError(const Reason, Path: string; Kind: TIOErrorKind): EInOutError;
begin
  Result := EInOutError.Create('memory file system: ' + Reason + ' (' + QuotedStr(Path) + ')');
  Result.ErrorKind := Kind;
end;

function MemoryFileNow: Int64;
begin
  Result := TInstant.Now.ToUnixNanos;
end;

constructor TMemoryFileSystem.TNode.Create(AKind: TFileKind; const AInode: UInt64);
begin
  inherited Create;
  Kind := AKind;
  Inode := AInode;
  LinkCount := 1;
  Permissions := [
    TFilePermission.fpOwnerRead,
    TFilePermission.fpOwnerWrite,
    TFilePermission.fpGroupRead,
    TFilePermission.fpOtherRead
  ];
  if Kind = TFileKind.fkDirectory then
    Permissions := Permissions +
        [
          TFilePermission.fpOwnerExecute,
          TFilePermission.fpGroupExecute,
          TFilePermission.fpOtherExecute
        ];
  if Kind = TFileKind.fkSymLink then
    // As Linux, whose links have every permission
    for var P := TFilePermission.fpOtherExecute to TFilePermission.fpOwnerRead do
      Include(Permissions, P);
  Created := MemoryFileNow;
  Accessed := Created;
  Modified := Created;
  StatusChanged := Created;
  if Kind = TFileKind.fkDirectory then
    Children := TDictionary<string, TNode>.Create;
end;

destructor TMemoryFileSystem.TNode.Destroy;
begin
  Children.Free;
  inherited Destroy;
end;

function TMemoryFileSystem.TNode.ReadOnly: Boolean;
begin
  Result := Permissions * AllWrite = [];
end;

procedure TMemoryFileSystem.TNode.Touch(const AtTime: Int64);
begin
  Modified := AtTime;
  StatusChanged := AtTime;
end;

procedure TMemoryFileSystem.TNode.CheckWritable(const Path: string);
begin
  if ReadOnly then
    raise MemoryFileError('file is read-only', Path, TIOErrorKind.ekPermissionDenied);
end;

function TMemoryFileSystem.TNode.FindChild(const Name: string): TNode;
begin
  if not Children.TryGetValue(Name, Result) then
    Result := nil;
end;

procedure TMemoryFileSystem.TNode.AddChild(const Name: string; Node: TNode; const AtTime: Int64);
begin
  Children.Add(Name, Node);
  Touch(AtTime);
end;

constructor TMemoryFile.Create(
  Node: TMemoryFileSystem.TNode;
  const Path: string;
  Mode: TFileOpenMode
);
begin
  inherited Create;
  FNode := Node;
  FPath := Path;
  FMode := Mode;
end;

procedure TMemoryFile.CheckOpen;
begin
  if FNode = nil then
    raise EInvalidOperation.Create('the file ' + QuotedStr(FPath) + ' is closed');
end;

procedure TMemoryFile.CheckWrite;
begin
  CheckOpen;
  if FMode = TFileOpenMode.omRead then
    raise MemoryFileError('file was opened for reading', FPath, TIOErrorKind.ekPermissionDenied);
  if not FCreated then
    FNode.CheckWritable(FPath);
end;

function TMemoryFile.Read(Count: Integer): TArray<Byte>;
begin
  CheckOpen;
  if FMode = TFileOpenMode.omWrite then
    raise MemoryFileError('file was opened for writing', FPath, TIOErrorKind.ekPermissionDenied);
  if Count < 0 then
    raise ERangeError.Create('read count is negative');
  var Available := Length(FNode.Bytes) - FPosition;
  if (Available <= 0) or (Count = 0) then
    Exit(nil);
  if Count > Available then
    Count := Available;
  var AtTime := MemoryFileNow;
  Result := System.Copy(FNode.Bytes, FPosition, Count);
  Inc(FPosition, Count);
  FNode.Accessed := AtTime;
end;

procedure TMemoryFile.Write(const Bytes: TArray<Byte>; Offset, Count: Integer);
begin
  CheckWrite;
  if (Offset < 0) or (Count < 0) or (Offset > Length(Bytes) - Count) then
    raise ERangeError.Create('write range is outside the byte array');
  if Count = 0 then
    Exit;
  if FPosition > MaxInt - Count then
    raise ERangeError.Create('memory file size exceeds MaxInt');
  var AtTime := MemoryFileNow;
  var EndPosition := FPosition + Count;
  if EndPosition > Length(FNode.Bytes) then
    SetLength(FNode.Bytes, EndPosition);
  for var I := 0 to Count - 1 do
    FNode.Bytes[FPosition + I] := Bytes[Offset + I];
  FPosition := EndPosition;
  FNode.Touch(AtTime);
end;

function TMemoryFile.Seek(const Offset: Int64; Origin: TFileSeekOrigin): Int64;
begin
  CheckOpen;
  var Base: Int64 := 0;
  case Origin of
    TFileSeekOrigin.fsoCurrent: Base := FPosition;
    TFileSeekOrigin.fsoEnd: Base := Length(FNode.Bytes);
  end;
  if (Offset < -Base) or (Offset > High(Int64) - Base) then
    raise MemoryFileError('seek position is out of range', FPath, TIOErrorKind.ekOther);
  FPosition := Base + Offset;
  Result := FPosition;
end;

function TMemoryFile.GetSize: Int64;
begin
  CheckOpen;
  Result := Length(FNode.Bytes);
end;

procedure TMemoryFile.SetSize(const Size: Int64);
begin
  CheckWrite;
  if (Size < 0) or (Size > MaxInt) then
    raise ERangeError.Create('memory file size is out of range');
  if Size <> Length(FNode.Bytes) then
  begin
    var AtTime := MemoryFileNow;
    SetLength(FNode.Bytes, Size);
    FNode.Touch(AtTime);
  end;
end;

procedure TMemoryFile.Flush;
begin
  CheckOpen;
end;

procedure TMemoryFile.Close;
begin
  FNode := nil;
end;

function MemoryPathIsAbsolute(const Path: string): Boolean;
begin
  Result := (Path <> '') and ((Path[1] = '/') or (Path[1] = '\'));
end;

function TMemoryFileSystem.NewNode(Kind: TFileKind): TNode;
begin
  Inc(FInodes.Last);
  Result := TNode.Create(Kind, FInodes.Last);
end;

// Puts the names of Path on the stack Names (Count of them), its first name on top.
procedure PushNames(const Path: string; var Names: TArray<string>; var Count: Integer);
begin
  var Parts := Path.Split(['/', '\']);
  if Length(Names) < Count + Length(Parts) then
    SetLength(Names, Count + Length(Parts));
  for var I := High(Parts) downto 0 do
    if (Parts[I] <> '') and (Parts[I] <> '.') then
    begin
      Names[Count] := Parts[I];
      Inc(Count);
    end;
end;

function TMemoryFileSystem.Walk(
  const Path: string;
  FollowLink: Boolean;
  out Parts: TArray<string>
): Boolean;
const
  // As many as Linux follows for one path
  MaxLinks = 40;
begin
  if (Path = '') or (Pos(#0, Path) <> 0) then
    raise MemoryFileError('invalid path', Path, TIOErrorKind.ekOther);
  // The names still to walk, the next one last
  var Names: TArray<string> := nil;
  var Left := 0;
  PushNames(Path, Names, Left);
  if not MemoryPathIsAbsolute(Path) then
    PushNames(FWorkingDirectory, Names, Left);
  // The nodes of Parts, nil for what is missing; Count of both are in use
  var Nodes: TArray<TNode> := nil;
  Parts := nil;
  var Count := 0;
  var Links := 0;
  // While Left is at least this, the names come from a link
  var LinkEnd := MaxInt;
  // How many names of Parts come before the first missing one that a link led to
  var Missing := MaxInt;
  while Left > 0 do
  begin
    Dec(Left);
    var Name := Names[Left];
    if Left < LinkEnd then
      LinkEnd := MaxInt;
    if Name = '..' then
    begin
      if Count > 0 then
        Dec(Count);
      if Count <= Missing then
        Missing := MaxInt;
      Continue;
    end;
    var Parent := FRoot;
    if Count > 0 then
      Parent := Nodes[Count - 1];
    var Node: TNode := nil;
    if (Parent <> nil) and (Parent.Kind = TFileKind.fkDirectory) then
      Node := Parent.FindChild(Name);
    if (Node <> nil) and (Node.Kind = TFileKind.fkSymLink) and (FollowLink or (Left > 0)) then
    begin
      Inc(Links);
      if Links > MaxLinks then
        raise MemoryFileError('too many symbolic links', Path, TIOErrorKind.ekOther);
      if LinkEnd = MaxInt then
        LinkEnd := Left;
      if MemoryPathIsAbsolute(Node.Target) then
        Count := 0;
      PushNames(Node.Target, Names, Left);
      Continue;
    end;
    if (Node = nil) and (LinkEnd <> MaxInt) and (Missing = MaxInt) then
      Missing := Count;
    if Count = Length(Parts) then
    begin
      SetLength(Parts, Count * 2 + 8);
      SetLength(Nodes, Length(Parts));
    end;
    Parts[Count] := Name;
    Nodes[Count] := Node;
    Inc(Count);
  end;
  SetLength(Parts, Count);
  Result := Missing <> MaxInt;
end;

function TMemoryFileSystem.PathParts(const Path: string; FollowLink: Boolean): TArray<string>;
begin
  Walk(Path, FollowLink, Result);
end;

function TMemoryFileSystem.DirectoryAt(
  const Parts: TArray<string>;
  Count: Integer;
  const Path: string;
  CreateMissing: Boolean
): TNode;
begin
  Result := FRoot;
  for var I := 0 to Count - 1 do
  begin
    var Child := Result.FindChild(Parts[I]);
    if Child = nil then
    begin
      if not CreateMissing then
        raise MemoryFileError('directory not found', Path, TIOErrorKind.ekNotFound);
      Child := NewNode(TFileKind.fkDirectory);
      Result.AddChild(Parts[I], Child, Child.Created);
    end;
    if Child.Kind <> TFileKind.fkDirectory then
      raise MemoryFileError('expected a directory', Path, TIOErrorKind.ekOther);
    Result := Child;
  end;
end;

function TMemoryFileSystem.NodeAt(const Parts: TArray<string>; const Path: string): TNode;
begin
  if Length(Parts) = 0 then
    Exit(FRoot);
  var Parent := DirectoryAt(Parts, High(Parts), Path);
  Result := Parent.FindChild(Parts[High(Parts)]);
  if Result = nil then
    raise MemoryFileError('path not found', Path, TIOErrorKind.ekNotFound);
end;

function TMemoryFileSystem.IsWithin(const Parts, Directory: TArray<string>): Boolean;
begin
  if Length(Parts) < Length(Directory) then
    Exit(False);
  for var I := 0 to High(Directory) do
    if Parts[I] <> Directory[I] then
      Exit(False);
  Result := True;
end;

procedure TMemoryFileSystem.Init(const WorkingDirectory: string);
begin
  if not MemoryPathIsAbsolute(WorkingDirectory) then
    raise EArgumentException.Create('the working directory must be an absolute path');
  FInodes := TCounter.Create;
  FRoot := NewNode(TFileKind.fkDirectory);
  var Parts := PathParts(WorkingDirectory);
  DirectoryAt(Parts, Length(Parts), WorkingDirectory, True);
  FWorkingDirectory := '/' + TStringHelper.Join('/', Parts);
end;

constructor TMemoryFileSystem.Create;
begin
  inherited Create;
  Init('/');
end;

constructor TMemoryFileSystem.Create(const WorkingDirectory: string);
begin
  inherited Create;
  Init(WorkingDirectory);
end;

constructor TMemoryFileSystem.CreateAt(const Owner: TMemoryFileSystem; Root: TNode);
begin
  inherited Create;
  FInodes := Owner.FInodes;
  FOwner := Owner;
  if Owner.FOwner <> nil then
    FOwner := Owner.FOwner;
  FRoot := Root;
  FWorkingDirectory := '/';
end;

function TMemoryFileSystem.HoldsWorkingDirectory(Node: TNode): Boolean;
begin
  if FOwner = nil then
    Exit(False);
  var Reached := FOwner.FRoot;
  for var Name in FOwner.PathParts(FOwner.FWorkingDirectory) do
  begin
    if (Reached = nil) or (Reached = Node) then
      Exit(Reached <> nil);
    Reached := Reached.FindChild(Name);
  end;
  Result := Reached = Node;
end;

function TMemoryFileSystem.OpenFile(const Path: string; Mode: TFileOpenMode): IFileHandle;
begin
  // A link is something already there for omCreateNew, even if it points to nothing
  var Parts := PathParts(Path, Mode <> TFileOpenMode.omCreateNew);
  if Length(Parts) = 0 then
    raise MemoryFileError('cannot open a directory', Path, TIOErrorKind.ekIsDirectory);
  var Parent := DirectoryAt(Parts, High(Parts), Path);
  var Name := Parts[High(Parts)];
  var Node := Parent.FindChild(Name);
  if Node = nil then
  begin
    if Mode < TFileOpenMode.omCreate then
      raise MemoryFileError('file not found', Path, TIOErrorKind.ekNotFound);
    Node := NewNode(TFileKind.fkFile);
    Parent.AddChild(Name, Node, Node.Created);
  end
  else
  begin
    if Node.Kind = TFileKind.fkDirectory then
      raise MemoryFileError('cannot open a directory', Path, TIOErrorKind.ekIsDirectory);
    if Mode = TFileOpenMode.omCreateNew then
      raise MemoryFileError('file already exists', Path, TIOErrorKind.ekAlreadyExists);
    if Mode <> TFileOpenMode.omRead then
      Node.CheckWritable(Path);
    if Mode = TFileOpenMode.omCreate then
    begin
      Node.Touch(MemoryFileNow);
      Node.Bytes := nil;
    end;
  end;
  Result := TMemoryFile.Create(Node, Path, Mode);
end;

function TMemoryFileSystem.TryLock(const Path: string; Shared: Boolean): IFileLock;
begin
  var Parts := PathParts(Path);
  // One who shares the lock need not be able to write to a file that exists
  var Mode := TFileOpenMode.omOpenOrCreate;
  if Shared and (Length(Parts) > 0) then
    if DirectoryAt(Parts, High(Parts), Path).FindChild(Parts[High(Parts)]) <> nil then
      Mode := TFileOpenMode.omRead;
  OpenFile(Path, Mode).Close;
  var Node := NodeAt(Parts, Path);
  if Node.LockedAlone or (not Shared and (Node.LockShares > 0)) then
    Exit(nil);
  Result := TMemoryLock.Create(Node, Shared);
end;

constructor TMemoryLock.Create(Node: TMemoryFileSystem.TNode; Shared: Boolean);
begin
  inherited Create;
  FNode := Node;
  FShared := Shared;
  if Shared then
    Inc(Node.LockShares)
  else
    Node.LockedAlone := True;
end;

destructor TMemoryLock.Destroy;
begin
  Release;
  inherited Destroy;
end;

procedure TMemoryLock.Release;
begin
  if FNode = nil then
    Exit;
  if FShared then
    Dec(FNode.LockShares)
  else
    FNode.LockedAlone := False;
  FNode := nil;
end;

function TMemoryFileSystem.GetInfo(const Path: string; FollowLink: Boolean): TFileSystemInfo;
begin
  var Node := NodeAt(PathParts(Path, FollowLink), Path);
  Result := Default(TFileSystemInfo);
  Result.Kind := Node.Kind;
  if Node.Kind = TFileKind.fkSymLink then
    Result.Size := TEncoding.UTF8.GetByteCount(Node.Target)
  else
    Result.Size := Length(Node.Bytes);
  Result.ReadOnly := Node.ReadOnly;
  Result.HasCreated := True;
  Result.Created := Node.Created;
  Result.HasAccessed := True;
  Result.Accessed := Node.Accessed;
  Result.HasModified := True;
  Result.Modified := Node.Modified;
  Result.HasPermissions := True;
  Result.Permissions := Node.Permissions;
  Result.HasStatusChanged := True;
  Result.StatusChanged := Node.StatusChanged;
  Result.HasIdentity := True;
  Result.Device := 1;
  Result.Inode := Node.Inode;
  Result.LinkCount := Node.LinkCount;
  Result.HasOwner := True;
  Result.UserId := Node.UserId;
  Result.GroupId := Node.GroupId;
end;

function TMemoryFileSystem.ListDirectory(const Path: string): TArray<TFileSystemEntry>;
begin
  var Parts := PathParts(Path);
  var Node := DirectoryAt(Parts, Length(Parts), Path);
  SetLength(Result, Node.Children.Count);
  var I := 0;
  for var Entry in Node.Children do
  begin
    Result[I].Name := Entry.Key;
    Result[I].Kind := Entry.Value.Kind;
    Inc(I);
  end;
end;

procedure TMemoryFileSystem.CreateDirectory(const Path: string; Recursive: Boolean);
begin
  var Parts: TArray<string>;
  var IntoMissing := Walk(Path, Recursive, Parts);
  if Recursive then
  begin
    // Nothing is created through a link that points to nothing, as in the OS
    if IntoMissing then
      raise MemoryFileError('path already exists', Path, TIOErrorKind.ekAlreadyExists);
    DirectoryAt(Parts, Length(Parts), Path, True);
    Exit;
  end;
  if Length(Parts) = 0 then
    raise MemoryFileError('path already exists', Path, TIOErrorKind.ekAlreadyExists);
  var Parent := DirectoryAt(Parts, High(Parts), Path);
  var Name := Parts[High(Parts)];
  if Parent.FindChild(Name) <> nil then
    raise MemoryFileError('path already exists', Path, TIOErrorKind.ekAlreadyExists);
  var Node := NewNode(TFileKind.fkDirectory);
  Parent.AddChild(Name, Node, Node.Created);
end;

procedure TMemoryFileSystem.RemoveDirectory(const Path: string);
begin
  var Parts := PathParts(Path, False);
  if IsWithin(PathParts(FWorkingDirectory), Parts) then
    raise MemoryFileError(
      'cannot remove the working directory or an ancestor',
      Path,
      TIOErrorKind.ekPermissionDenied
    );
  var Parent := DirectoryAt(Parts, High(Parts), Path);
  var Name := Parts[High(Parts)];
  var Node := Parent.FindChild(Name);
  if Node = nil then
    raise MemoryFileError('directory not found', Path, TIOErrorKind.ekNotFound);
  if Node.Kind <> TFileKind.fkDirectory then
    raise MemoryFileError('expected a directory', Path, TIOErrorKind.ekOther);
  if HoldsWorkingDirectory(Node) then
    raise MemoryFileError(
      'cannot remove the working directory or an ancestor',
      Path,
      TIOErrorKind.ekPermissionDenied
    );
  if Node.Children.Count <> 0 then
    raise MemoryFileError('directory is not empty', Path, TIOErrorKind.ekOther);
  var AtTime := MemoryFileNow;
  Parent.Children.Remove(Name);
  Parent.Touch(AtTime);
end;

procedure TMemoryFileSystem.RemoveFile(const Path: string);
begin
  var Parts := PathParts(Path, False);
  if Length(Parts) = 0 then
    raise MemoryFileError('cannot remove a directory as a file', Path, TIOErrorKind.ekIsDirectory);
  var Parent := DirectoryAt(Parts, High(Parts), Path);
  var Name := Parts[High(Parts)];
  var Node := Parent.FindChild(Name);
  if Node = nil then
    raise MemoryFileError('file not found', Path, TIOErrorKind.ekNotFound);
  if Node.Kind = TFileKind.fkDirectory then
    raise MemoryFileError('cannot remove a directory as a file', Path, TIOErrorKind.ekIsDirectory);
  var AtTime := MemoryFileNow;
  Parent.Children.Remove(Name);
  Parent.Touch(AtTime);
  // Seen under its other names
  Dec(Node.LinkCount);
  Node.StatusChanged := AtTime;
end;

procedure TMemoryFileSystem.Rename(const OldPath, NewPath: string);
begin
  var OldParts := PathParts(OldPath, False);
  var NewParts := PathParts(NewPath, False);
  if IsWithin(PathParts(FWorkingDirectory), OldParts) then
    raise MemoryFileError(
      'cannot move the working directory or an ancestor',
      OldPath,
      TIOErrorKind.ekPermissionDenied
    );
  var OldParent := DirectoryAt(OldParts, High(OldParts), OldPath);
  var OldName := OldParts[High(OldParts)];
  var Node := OldParent.FindChild(OldName);
  if Node = nil then
    raise MemoryFileError('path not found', OldPath, TIOErrorKind.ekNotFound);
  if HoldsWorkingDirectory(Node) then
    raise MemoryFileError(
      'cannot move the working directory or an ancestor',
      OldPath,
      TIOErrorKind.ekPermissionDenied
    );
  if IsWithin(NewParts, OldParts) then
  begin
    if Length(NewParts) = Length(OldParts) then
      Exit;
    raise MemoryFileError('cannot move a path into itself', NewPath, TIOErrorKind.ekOther);
  end;
  if Length(NewParts) = 0 then
    raise MemoryFileError('path already exists', NewPath, TIOErrorKind.ekAlreadyExists);
  var NewParent := DirectoryAt(NewParts, High(NewParts), NewPath);
  var NewName := NewParts[High(NewParts)];
  if NewParent.FindChild(NewName) <> nil then
    raise MemoryFileError('path already exists', NewPath, TIOErrorKind.ekAlreadyExists);
  var AtTime := MemoryFileNow;
  NewParent.AddChild(NewName, Node, AtTime);
  OldParent.Children.Remove(OldName);
  OldParent.Touch(AtTime);
  Node.StatusChanged := AtTime;
end;

procedure TMemoryFileSystem.CopyFile(const Source, Dest: string);
begin
  var Src := NodeAt(PathParts(Source), Source);
  if Src.Kind <> TFileKind.fkFile then
    raise MemoryFileError('cannot copy a directory as a file', Source, TIOErrorKind.ekIsDirectory);
  var Parts := PathParts(Dest);
  if Length(Parts) = 0 then
    raise MemoryFileError('cannot replace a directory', Dest, TIOErrorKind.ekIsDirectory);
  var Parent := DirectoryAt(Parts, High(Parts), Dest);
  var Name := Parts[High(Parts)];
  var Target := Parent.FindChild(Name);
  if Target = Src then
    raise MemoryFileError(
      'the source and the destination are the same file',
      Dest,
      TIOErrorKind.ekOther
    );
  if Target = nil then
  begin
    Target := NewNode(TFileKind.fkFile);
    Target.Bytes := System.Copy(Src.Bytes);
    Parent.AddChild(Name, Target, Target.Created);
  end
  else
  begin
    if Target.Kind <> TFileKind.fkFile then
      raise MemoryFileError('cannot replace a directory', Dest, TIOErrorKind.ekIsDirectory);
    Target.CheckWritable(Dest);
    var AtTime := MemoryFileNow;
    Target.Bytes := System.Copy(Src.Bytes);
    Target.Touch(AtTime);
  end;
end;

procedure TMemoryFileSystem.SetTime(const Path: string; Kind: TFileTimeKind; const Nanos: Int64);
begin
  var Node := NodeAt(PathParts(Path), Path);
  Node.StatusChanged := MemoryFileNow;
  case Kind of
    TFileTimeKind.ftCreation: Node.Created := Nanos;
    TFileTimeKind.ftLastAccess: Node.Accessed := Nanos;
    TFileTimeKind.ftLastWrite: Node.Modified := Nanos;
  end;
end;

procedure TMemoryFileSystem.SetReadOnly(const Path: string; ReadOnly: Boolean);
begin
  var Node := NodeAt(PathParts(Path), Path);
  Node.StatusChanged := MemoryFileNow;
  if ReadOnly then
    Node.Permissions := Node.Permissions - AllWrite
  else
    Include(Node.Permissions, TFilePermission.fpOwnerWrite);
end;

function TMemoryFileSystem.Canonicalize(const Path: string): string;
begin
  var Parts := PathParts(Path);
  NodeAt(Parts, Path);
  Result := '/' + TStringHelper.Join('/', Parts);
end;

procedure TMemoryFileSystem.SetPermissions(
  const Path: string;
  const Permissions: TFilePermissions
);
begin
  var Node := NodeAt(PathParts(Path), Path);
  Node.StatusChanged := MemoryFileNow;
  Node.Permissions := Permissions;
end;

procedure TMemoryFileSystem.SetOwner(
  const Path: string;
  const UserId, GroupId: Int64;
  FollowLink: Boolean
);
begin
  TMemoryOwners.Check(UserId);
  TMemoryOwners.Check(GroupId);
  var Node := NodeAt(PathParts(Path, FollowLink), Path);
  Node.StatusChanged := MemoryFileNow;
  if UserId >= 0 then
    Node.UserId := Cardinal(UserId);
  if GroupId >= 0 then
    Node.GroupId := Cardinal(GroupId);
end;

// The time of the change is that of the creation, as nothing waits in between.
function TMemoryFileSystem.CreateNewFile(
  const Path: string;
  const Permissions: TFilePermissions
): IFileHandle;
begin
  Result := OpenFile(Path, TFileOpenMode.omCreateNew);
  var F := Result as TMemoryFile;
  F.FCreated := True;
  F.FNode.Permissions := Permissions;
end;

procedure TMemoryFileSystem.CreateNewDirectory(
  const Path: string;
  const Permissions: TFilePermissions
);
begin
  CreateDirectory(Path, False);
  NodeAt(PathParts(Path, False), Path).Permissions := Permissions;
end;

procedure TMemoryFileSystem.CreateSymLink(const Path, Target: string);
begin
  if (Target = '') or (Pos(#0, Target) <> 0) then
    raise MemoryFileError('invalid target of a link', Target, TIOErrorKind.ekOther);
  var Parts := PathParts(Path, False);
  if Length(Parts) = 0 then
    raise MemoryFileError('path already exists', Path, TIOErrorKind.ekAlreadyExists);
  var Parent := DirectoryAt(Parts, High(Parts), Path);
  var Name := Parts[High(Parts)];
  if Parent.FindChild(Name) <> nil then
    raise MemoryFileError('path already exists', Path, TIOErrorKind.ekAlreadyExists);
  var Node := NewNode(TFileKind.fkSymLink);
  Node.Target := Target;
  Parent.AddChild(Name, Node, Node.Created);
end;

function TMemoryFileSystem.ReadLink(const Path: string): string;
begin
  var Node := NodeAt(PathParts(Path, False), Path);
  if Node.Kind <> TFileKind.fkSymLink then
    raise MemoryFileError('not a symbolic link', Path, TIOErrorKind.ekOther);
  Result := Node.Target;
end;

procedure TMemoryFileSystem.CreateHardLink(const Path, Target: string);
begin
  var Node := NodeAt(PathParts(Target, False), Target);
  var Parts := PathParts(Path, False);
  if Length(Parts) = 0 then
    raise MemoryFileError('path already exists', Path, TIOErrorKind.ekAlreadyExists);
  var Parent := DirectoryAt(Parts, High(Parts), Path);
  var Name := Parts[High(Parts)];
  if Parent.FindChild(Name) <> nil then
    raise MemoryFileError('path already exists', Path, TIOErrorKind.ekAlreadyExists);
  if Node.Kind = TFileKind.fkDirectory then
    raise MemoryFileError('cannot link to a directory', Target, TIOErrorKind.ekIsDirectory);
  var AtTime := MemoryFileNow;
  Parent.AddChild(Name, Node, AtTime);
  Inc(Node.LinkCount);
  Node.StatusChanged := AtTime;
end;

type
  // The names checked on a file system whose root is the directory held open (Tree). Nothing
  // waits between the check and the operation, so no other task comes in between. Under
  // FollowOutside, on the whole file system by the path of the directory (Tree is nil).
  TMemoryScope = class(TCheckedScope)
  private
    FTree: TMemoryFileSystem;
  protected
    function Below(const Path: string): IDirectoryScope; override;
    function WithLinks(ALinks: TScopeLinks): IDirectoryScope; override;
    function ReasonOf(const E: EInOutError): string; override;
  public
    constructor Create(const Tree: TMemoryFileSystem; Links: TScopeLinks);
    constructor CreateOutside(const FS: TMemoryFileSystem; const Path: string);
    function IsRaceFree: Boolean; override;
  end;

constructor TMemoryScope.Create(const Tree: TMemoryFileSystem; Links: TScopeLinks);
begin
  inherited Create(Tree, '/', Links);
  FTree := Tree;
end;

constructor TMemoryScope.CreateOutside(const FS: TMemoryFileSystem; const Path: string);
begin
  inherited Create(FS, Path, TScopeLinks.FollowOutside);
end;

function TMemoryScope.Below(const Path: string): IDirectoryScope;
begin
  if FTree = nil then
    Result := inherited Below(Path)
  else
    Result := FTree.OpenScope(Path, Links);
end;

function TMemoryScope.WithLinks(ALinks: TScopeLinks): IDirectoryScope;
begin
  if FTree = nil then
    Result := inherited WithLinks(ALinks)
  else
    Result := FTree.OpenScope('/', ALinks);
end;

// The reason in a MemoryFileError.
function TMemoryScope.ReasonOf(const E: EInOutError): string;
begin
  Result := E.Message;
  var PathStart := Pos(' (''', Result);
  if PathStart > 0 then
    SetLength(Result, PathStart - 1);
end;

function TMemoryScope.IsRaceFree: Boolean;
begin
  Result := FTree <> nil;
end;

function TMemoryFileSystem.OpenScope(const Path: string; Links: TScopeLinks): IDirectoryScope;
begin
  var Node := NodeAt(PathParts(Path), Path);
  if Node.Kind <> TFileKind.fkDirectory then
    raise MemoryFileError('expected a directory', Path, TIOErrorKind.ekOther);
  if Links = TScopeLinks.FollowOutside then
    Result := TMemoryScope.CreateOutside(Self, Canonicalize(Path))
  else
    Result := TMemoryScope.Create(TMemoryFileSystem.CreateAt(Self, Node), Links);
end;
