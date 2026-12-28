// TFileLock (docs/spec/stdlib/Puy.Paths/TFileLock.md): the locks of the file system in use, and
// the waiting for them.

constructor TFileLock.CreateOver(const ALock: IFileLock; const APath: string);
begin
  inherited Create;
  FLock := ALock;
  FPath := APath;
end;

destructor TFileLock.Destroy;
begin
  Release;
  inherited Destroy;
end;

procedure TFileLock.Release;
begin
  if FLock = nil then
    Exit;
  var Held := FLock;
  FLock := nil;
  Held.Release;
end;

class function TFileLock.Take(const Path: string; Shared: Boolean; out Lock: TFileLock): Boolean;
begin
  Lock := nil;
  if Path = '' then
    raise EArgumentException.Create('the path is empty');
  var FS := TFileSystem.Installed;
  if FS = nil then
    FS := TFileSystem.Host;
  var Locks: IFileSystemLocks;
  if not Supports(FS, IFileSystemLocks, Locks) then
  begin
    var E := ENotSupportedException.Create(
      'the installed file system cannot lock file ''' + Path + ''''
    );
    E.ErrorKind := TIOErrorKind.ekUnsupported;
    raise E;
  end;
  try
    var Taken := Locks.TryLock(Path, Shared);
    if Taken <> nil then
      Lock := TFileLock.CreateOver(Taken, Path);
  except
    on E: EInOutError do
      // A missing file is created, so what is missing is its directory
      if E.ErrorKind = TIOErrorKind.ekNotFound then
      begin
        var Missing := EDirectoryNotFoundException.Create(
          'cannot lock file ''' + Path + ''': directory not found'
        );
        Missing.ErrorKind := TIOErrorKind.ekNotFound;
        Missing.ErrorCode := E.ErrorCode;
        raise Missing;
      end
      else
        raise;
  end;
  Result := Lock <> nil;
end;

class function TFileLock.WaitFor(const Path: string; Shared: Boolean): TFileLock;
const
  // Milliseconds
  LongestPause = 100;
begin
  // The OS can wait for a lock too, but nothing could stop that: neither a deadline nor a
  // cancellation
  var Pause := 1;
  while not Take(Path, Shared, Result) do
  begin
    Sleep(Pause);
    Pause := Pause * 2;
    if Pause > LongestPause then
      Pause := LongestPause;
  end;
end;

class function TFileLock.TryAcquire(const Path: string; out Lock: TFileLock): Boolean;
begin
  Result := Take(Path, False, Lock);
end;

class function TFileLock.Acquire(const Path: string): TFileLock;
begin
  Result := WaitFor(Path, False);
end;

class function TFileLock.TryAcquireShared(const Path: string; out Lock: TFileLock): Boolean;
begin
  Result := Take(Path, True, Lock);
end;

class function TFileLock.AcquireShared(const Path: string): TFileLock;
begin
  Result := WaitFor(Path, True);
end;
