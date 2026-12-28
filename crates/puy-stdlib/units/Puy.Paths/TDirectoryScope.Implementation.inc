// TDirectoryScope (docs/spec/stdlib/Puy.Paths/TDirectoryScope.md): the exceptions and the whole
// files of TFile on the IDirectoryScope of the file system in use.

type
  // Uses TCheckedScope's protected functions.
  TScopeOpener = class(TCheckedScope)
  public
    class procedure DeleteTree(
      const Scope: IDirectoryScope;
      const Name: string;
      Links: TScopeLinks;
      Options: TDeleteTreeOptions
    ); static;
  end;

  // Uses TFileStream's protected functions.
  TScopeStream = class(TFileStream)
  public
    class function Wrap(const F: IFileHandle; const Name: string): TFileStream; static;
  end;

  // Uses TFileSystem's protected checks.
  TScopeNames = class(TFileSystem)
  public
    // EArgumentException for a name that is not one of an entry.
    class procedure CheckEntry(const Name: string); static;
  end;

class procedure TScopeNames.CheckEntry(const Name: string);
begin
  CheckScopeName(Name, True);
end;

class procedure TScopeOpener.DeleteTree(
  const Scope: IDirectoryScope;
  const Name: string;
  Links: TScopeLinks;
  Options: TDeleteTreeOptions
);
begin
  DeleteTreeIn(Scope, Name, Links, TDeleteTreeOption.CrossMounts in Options);
end;

class function TScopeStream.Wrap(const F: IFileHandle; const Name: string): TFileStream;
begin
  Result := CreateOver(F, Name);
end;

// The exceptions of the operation Op on Name for the failure E of finding it (nil if there
// is none).
function NoFile(const Op, Name: string; const E: EInOutError): EFileNotFoundException;
begin
  Result := EFileNotFoundException.Create('cannot ' + Op + ' ''' + Name + ''': file not found');
  Result.ErrorKind := TIOErrorKind.ekNotFound;
  if E <> nil then
    Result.ErrorCode := E.ErrorCode;
end;

function NoDirectory(const Op, Name: string; const E: EInOutError): EDirectoryNotFoundException;
begin
  Result := EDirectoryNotFoundException.Create(
    'cannot ' + Op + ' ''' + Name + ''': directory not found'
  );
  Result.ErrorKind := TIOErrorKind.ekNotFound;
  Result.ErrorCode := E.ErrorCode;
end;

function ThereAlready(const Op, Name: string): EInOutError;
begin
  Result := EInOutError.Create('cannot ' + Op + ' ''' + Name + ''': already exists');
  Result.ErrorKind := TIOErrorKind.ekAlreadyExists;
end;

constructor TDirectoryScope.CreateOver(
  const AScope: IDirectoryScope;
  const APath: string;
  ALinks: TScopeLinks
);
begin
  inherited Create;
  FScope := AScope;
  FPath := APath;
  FLinks := ALinks;
  FIsRaceFree := AScope.IsRaceFree;
end;

constructor TDirectoryScope.Create(const Path: string; Links: TScopeLinks);
begin
  inherited Create;
  if Path = '' then
    raise EArgumentException.Create('the path is empty');
  FPath := Path;
  FLinks := Links;
  try
    FScope := TCheckedScope.OpenInUse(Path, Links);
  except
    on E: EInOutError do
      if E.ErrorKind = TIOErrorKind.ekNotFound then
        raise NoDirectory('open directory', Path, E)
      else
        raise;
  end;
  FIsRaceFree := FScope.IsRaceFree;
end;

destructor TDirectoryScope.Destroy;
begin
  Close;
  inherited Destroy;
end;

procedure TDirectoryScope.Close;
begin
  if FScope = nil then
    Exit;
  var Open := FScope;
  FScope := nil;
  Open.Close;
end;

function TDirectoryScope.Scope: IDirectoryScope;
begin
  if FScope = nil then
    raise EInvalidOperation.Create('the directory ''' + FPath + ''' is closed');
  Result := FScope;
end;

class function TDirectoryScope.LowerLayer(const Directory: TDirectoryScope): IDirectoryScope;
begin
  Result := Directory.Scope;
end;

function TDirectoryScope.OpenScope(const Name: string): TDirectoryScope;
begin
  try
    Result := TDirectoryScope.CreateOver(
      Scope.OpenScope(Name),
      TPath.Combine(FPath, Name),
      FLinks
    );
  except
    on E: EInOutError do
      if E.ErrorKind = TIOErrorKind.ekNotFound then
        raise NoDirectory('open directory', Name, E)
      else
        raise;
  end;
end;

// The exception of TFile for the failure E of opening Name as How asks, nil for E itself.
function OpenFailure(
  const Op, Name: string;
  How: TFileOpenMode;
  const E: EInOutError
): Exception;
begin
  var Creates := How >= TFileOpenMode.omCreate;
  case E.ErrorKind of
    TIOErrorKind.ekPathEscapes, TIOErrorKind.ekAlreadyExists: Exit(nil);
    TIOErrorKind.ekNotFound:
      if Creates then
        Exit(NoDirectory(Op, Name, E))
      else
        Exit(NoFile(Op, Name, E));
    TIOErrorKind.ekIsDirectory:
      if How = TFileOpenMode.omCreateNew then
        Exit(ThereAlready(Op, Name));
  end;
  var Failure: EStreamError;
  if Creates then
    Failure := EFCreateError.Create(E.Message)
  else
    Failure := EFOpenError.Create(E.Message);
  Failure.ErrorKind := E.ErrorKind;
  Failure.ErrorCode := E.ErrorCode;
  Result := Failure;
end;

function TDirectoryScope.OpenAs(
  const Op, Name: string;
  How: TFileOpenMode
): TFileStream;
begin
  try
    Result := TScopeStream.Wrap(Scope.OpenFile(Name, How), Name);
  except
    on E: EInOutError do
    begin
      var Failure := OpenFailure(Op, Name, How, E);
      if Failure <> nil then
        raise Failure;
      raise;
    end;
  end;
end;

// Opens the existing file Name as How asks, or creates it without cutting what another program
// puts there meanwhile.
function TDirectoryScope.KeepOrCreate(
  const Op, Name: string;
  How: TFileOpenMode
): TFileStream;
begin
  try
    Exit(OpenAs(Op, Name, How));
  except
    on EFileNotFoundException do
    begin
      // Created below
    end;
  end;
  Result := OpenAs(Op, Name, TFileOpenMode.omOpenOrCreate);
end;

function TDirectoryScope.Open(const Name: string; Mode: TFileMode): TFileStream;
begin
  Result := Open(Name, Mode, TFileAccess.faReadWrite);
end;

function TDirectoryScope.Open(
  const Name: string;
  Mode: TFileMode;
  Access: TFileAccess
): TFileStream;
begin
  // The first three of TFileOpenMode are in the order of TFileAccess
  var Way := TFileOpenMode(Ord(Access));
  case Mode of
    TFileMode.fmCreateNew: Result := OpenAs('create file', Name, TFileOpenMode.omCreateNew);
    TFileMode.fmCreate: Result := OpenAs('create file', Name, TFileOpenMode.omCreate);
    TFileMode.fmTruncate:
    begin
      Result := OpenAs('open file', Name, TFileOpenMode.omReadWrite);
      Result.Size := 0;
    end;
    TFileMode.fmAppend:
    begin
      Result := KeepOrCreate('append to file', Name, TFileOpenMode.omWrite);
      Result.Seek(0, TSeekOrigin.soEnd);
    end;
    TFileMode.fmOpenOrCreate: Result := KeepOrCreate('create file', Name, Way);
  else
    Result := OpenAs('open file', Name, Way);
  end;
end;

function TDirectoryScope.OpenRead(const Name: string): TFileStream;
begin
  Result := Open(Name, TFileMode.fmOpen, TFileAccess.faRead);
end;

function TDirectoryScope.CreateNew(
  const Name: string;
  const Permissions: TFilePermissions
): TFileStream;
const
  Op = 'create file';
begin
  try
    Result := TScopeStream.Wrap(Scope.CreateNewFile(Name, Permissions), Name);
  except
    on E: EInOutError do
    begin
      var Failure := OpenFailure(Op, Name, TFileOpenMode.omCreateNew, E);
      if Failure <> nil then
        raise Failure;
      raise;
    end;
  end;
end;

function TDirectoryScope.ReadAllBytes(const Name: string): TBytes;
const
  ChunkSize = 64 * 1024;
begin
  var S := OpenAs('read file', Name, TFileOpenMode.omRead);
  try
    // The reported size may be wrong. One byte more finds the end without growing.
    var Size := S.Size;
    if (Size < 0) or (Size >= MaxInt) then
      Size := 0;
    SetLength(Result, Size + 1);
    var Total := 0;
    while True do
    begin
      Inc(Total, S.Read(Result, Total, Length(Result) - Total));
      if Total < Length(Result) then
        Break;
      if Total > MaxInt - ChunkSize then
        raise EOutOfMemory.Create('the file ''' + Name + ''' is too large for an array');
      SetLength(Result, Total + ChunkSize);
    end;
    SetLength(Result, Total);
  finally
    S.Close;
  end;
end;

procedure TDirectoryScope.WriteAllBytes(const Name: string; const Bytes: TBytes);
begin
  var S := OpenAs('write file', Name, TFileOpenMode.omCreate);
  try
    S.WriteBuffer(Bytes, Length(Bytes));
  finally
    S.Close;
  end;
end;

function TDirectoryScope.ReadAllText(const Name: string): string;
begin
  var Bytes := ReadAllBytes(Name);
  // By the byte order mark, or UTF-8
  var Encoding: TEncoding := nil;
  var Skip := TEncoding.GetBufferEncoding(Bytes, Encoding);
  Result := Encoding.GetString(Bytes, Skip, Length(Bytes) - Skip);
end;

function TDirectoryScope.ReadAllText(const Name: string; const Encoding: TEncoding): string;
begin
  if Encoding = nil then
    raise EArgumentException.Create('the encoding is nil');
  var Bytes := ReadAllBytes(Name);
  var Same := Encoding;
  var Skip := TEncoding.GetBufferEncoding(Bytes, Same);
  Result := Encoding.GetString(Bytes, Skip, Length(Bytes) - Skip);
end;

procedure TDirectoryScope.WriteAllText(const Name, Contents: string);
begin
  WriteAllBytes(Name, TEncoding.UTF8.GetBytes(Contents));
end;

procedure TDirectoryScope.WriteAllText(
  const Name, Contents: string;
  const Encoding: TEncoding
);
begin
  if Encoding = nil then
    raise EArgumentException.Create('the encoding is nil');
  WriteAllBytes(Name, Encoding.GetPreamble + Encoding.GetBytes(Contents));
end;

// Whether anything (a link itself, too) is at Name, or suNone for a name that Rename refuses.
function TDirectoryScope.Look(const Name: string): TScopeUse;
begin
  Result := TScopeUse.suTaken;
  try
    Scope.GetInfo(Name, False);
  except
    on E: EInOutError do
      if E.ErrorKind = TIOErrorKind.ekNotFound then
        Result := TScopeUse.suFree
      else
        Result := TScopeUse.suNone;
  end;
end;

function TDirectoryScope.Exists(const Name: string; FollowLink: Boolean): Boolean;
begin
  var Open := Scope;
  Result := True;
  try
    Open.GetInfo(Name, FollowLink);
  except
    on EInOutError do
      Result := False;
    on EArgumentException do
      Result := False;
  end;
end;

function TDirectoryScope.GetInfo(const Name: string; FollowLink: Boolean): TFileSystemInfo;
begin
  try
    Result := Scope.GetInfo(Name, FollowLink);
  except
    on E: EInOutError do
      if E.ErrorKind = TIOErrorKind.ekNotFound then
        raise NoFile('read the attributes of', Name, E)
      else
        raise;
  end;
end;

function TDirectoryScope.GetEntries(const Name: string): TArray<TFileSystemEntry>;
begin
  var Entries: TArray<TFileSystemEntry>;
  try
    Entries := Scope.ListDirectory(Name);
  except
    on E: EInOutError do
      if E.ErrorKind = TIOErrorKind.ekNotFound then
        raise NoDirectory('list directory', Name, E)
      else
        raise;
  end;
  var Names: TArray<string>;
  SetLength(Names, Length(Entries));
  for var I := 0 to High(Entries) do
    Names[I] := Entries[I].Name;
  SetLength(Result, Length(Entries));
  var Order := CodePointOrder(Names);
  for var I := 0 to High(Order) do
    Result[I] := Entries[Order[I]];
end;

procedure TDirectoryScope.CreateDirectory(const Name: string);
begin
  Scope.CreateDirectory(Name, True);
end;

procedure TDirectoryScope.CreateNewDirectory(
  const Name: string;
  const Permissions: TFilePermissions
);
begin
  try
    Scope.CreateNewDirectory(Name, Permissions);
  except
    on E: EInOutError do
      if E.ErrorKind = TIOErrorKind.ekNotFound then
        raise NoDirectory('create directory', Name, E)
      else
        raise;
  end;
end;

procedure TDirectoryScope.DeleteFile(const Name: string);
begin
  Scope.RemoveFile(Name);
end;

procedure TDirectoryScope.DeleteDirectory(const Name: string);
begin
  try
    Scope.RemoveDirectory(Name);
  except
    on E: EInOutError do
      if E.ErrorKind = TIOErrorKind.ekNotFound then
        raise NoDirectory('delete directory', Name, E)
      else
        raise;
  end;
end;

procedure TDirectoryScope.DeleteTree(const Name: string; Options: TDeleteTreeOptions);
begin
  try
    TScopeOpener.DeleteTree(Scope, Name, FLinks, Options);
  except
    on E: EInOutError do
      if E.ErrorKind = TIOErrorKind.ekNotFound then
        raise NoDirectory('delete tree', Name, E)
      else
        raise;
  end;
end;

procedure TDirectoryScope.Move(const OldName, NewName: string);
const
  Op = 'move';
begin
  TScopeNames.CheckEntry(OldName);
  TScopeNames.CheckEntry(NewName);
  var Between := OldName + ''' to ''' + NewName;
  // As in TFile.Move, also where the OS would replace what is there. A name that leads out is
  // for Rename to refuse.
  var Old := Look(OldName);
  var New := Look(NewName);
  if (Old <> TScopeUse.suNone) and (New <> TScopeUse.suNone) then
  begin
    if Old = TScopeUse.suFree then
      raise NoFile(Op, OldName, nil);
    if New = TScopeUse.suTaken then
      raise ThereAlready(Op, Between);
  end;
  try
    Scope.Rename(OldName, NewName);
  except
    on E: EInOutError do
      if E.ErrorKind = TIOErrorKind.ekNotFound then
        raise NoDirectory(Op, Between, E)
      else
        raise;
  end;
end;

procedure TDirectoryScope.CreateSymLink(const Name, Target: string);
begin
  if Target = '' then
    raise EArgumentException.Create('the target of the link is empty');
  try
    Scope.CreateSymLink(Name, Target);
  except
    on E: EInOutError do
      if E.ErrorKind = TIOErrorKind.ekNotFound then
        raise NoDirectory('create link', Name, E)
      else
        raise;
  end;
end;

function TDirectoryScope.GetSymLinkTarget(const Name: string): string;
begin
  try
    Result := Scope.ReadLink(Name);
  except
    on E: EInOutError do
      if E.ErrorKind = TIOErrorKind.ekNotFound then
        raise NoFile('read link', Name, E)
      else
        raise;
  end;
end;

procedure TDirectoryScope.CreateHardLink(const Name, Target: string);
begin
  try
    Scope.CreateHardLink(Name, Target);
  except
    on E: EInOutError do
      if E.ErrorKind <> TIOErrorKind.ekNotFound then
        raise
      else if Look(Target) = TScopeUse.suTaken then
        raise NoDirectory('create hard link', Name, E)
      else
        raise NoFile('link to', Target, E);
  end;
end;

procedure TDirectoryScope.SetPermissions(
  const Name: string;
  const Permissions: TFilePermissions
);
begin
  try
    Scope.SetPermissions(Name, Permissions);
  except
    on E: EInOutError do
      if E.ErrorKind = TIOErrorKind.ekNotFound then
        raise NoFile('set the permissions of', Name, E)
      else
        raise;
  end;
end;

procedure TDirectoryScope.SetOwner(
  const Name: string;
  const UserId, GroupId: Int64;
  FollowLink: Boolean
);
begin
  try
    Scope.SetOwner(Name, UserId, GroupId, FollowLink);
  except
    on E: EInOutError do
      if E.ErrorKind = TIOErrorKind.ekNotFound then
        raise NoFile('set the owner of', Name, E)
      else
        raise;
  end;
end;

procedure TDirectoryScope.SetLastWriteInstant(
  const Name: string;
  const LastWriteInstant: TInstant
);
begin
  try
    Scope.SetTime(Name, TFileTimeKind.ftLastWrite, LastWriteInstant.ToUnixNanos);
  except
    on E: EInOutError do
      if E.ErrorKind = TIOErrorKind.ekNotFound then
        raise NoFile('set the time of', Name, E)
      else
        raise;
  end;
end;
