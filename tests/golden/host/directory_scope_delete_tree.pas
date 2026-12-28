// puy-test: no-fs, clock=42
program DirectoryScopeDeleteTree;

// TDirectoryScope.DeleteTree (docs/spec/stdlib/Puy.Paths/TDirectoryScope.md 5.1): what goes and
// what stays, the same in TMemoryFileSystem and in a file system without IFileSystemScopes, then
// what only an installed file system shows: mounts, failures and scopes of its own.
// crates/puy-testsuite/tests/directory_scope.rs runs this program in a directory of the OS, given
// as its argument, and expects the first part of the same output; .github/scripts/
// try-wasi-scopes.py runs it on WASI.

uses
  System.SysUtils, System.Classes, System.IOUtils, Puy.Paths, Puy.Tasks, Puy.Testing;

type
  // Without IFileSystemScopes. `disk` is another device, and nobody deletes `locked`.
  TPlainFs = class(TRefObject, IFileSystem, IFileSystemLinks)
  private
    FInner: TMemoryFileSystem;
    FOnRemove: TProc;
  public
    constructor Create(const Inner: TMemoryFileSystem);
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
    procedure CreateSymLink(const Path, Target: string);
    function ReadLink(const Path: string): string;
    procedure CreateHardLink(const Path, Target: string);
    property OnRemove: TProc read FOnRemove write FOnRemove;
  end;

  // A scope that a program wrote, around another one. It counts those that are open.
  TOwnScope = class(TRefObject, IDirectoryScope)
  private
    FInner: IDirectoryScope;
  public
    class var Open, Most: Integer;
    constructor Create(const Inner: IDirectoryScope);
    function OpenFile(const Name: string; Mode: TFileOpenMode): IFileHandle;
    function CreateNewFile(const Name: string; const Permissions: TFilePermissions): IFileHandle;
    function OpenScope(const Name: string): IDirectoryScope;
    function GetInfo(const Name: string; FollowLink: Boolean): TFileSystemInfo;
    function ListDirectory(const Name: string): TArray<TFileSystemEntry>;
    procedure CreateDirectory(const Name: string; Recursive: Boolean);
    procedure CreateNewDirectory(const Name: string; const Permissions: TFilePermissions);
    procedure RemoveDirectory(const Name: string);
    procedure RemoveFile(const Name: string);
    procedure Rename(const OldName, NewName: string);
    procedure SetTime(const Name: string; Kind: TFileTimeKind; const Nanos: Int64);
    procedure SetPermissions(const Name: string; const Permissions: TFilePermissions);
    procedure SetOwner(const Name: string; const UserId, GroupId: Int64; FollowLink: Boolean);
    procedure CreateSymLink(const Name, Target: string);
    function ReadLink(const Name: string): string;
    procedure CreateHardLink(const Name, Target: string);
    function IsRaceFree: Boolean;
    procedure Close;
  end;

  TOwnScopesFs = class(TPlainFs, IFileSystem, IFileSystemScopes)
  public
    function OpenScope(const Path: string; Links: TScopeLinks): IDirectoryScope;
  end;

constructor TPlainFs.Create(const Inner: TMemoryFileSystem);
begin
  inherited Create;
  FInner := Inner;
end;

function TPlainFs.OpenFile(const Path: string; Mode: TFileOpenMode): IFileHandle;
begin
  Result := FInner.OpenFile(Path, Mode);
end;

function TPlainFs.GetInfo(const Path: string; FollowLink: Boolean): TFileSystemInfo;
begin
  Result := FInner.GetInfo(Path, FollowLink);
  if Path.Contains('/disk') then
    Result.Device := 2;
end;

function TPlainFs.ListDirectory(const Path: string): TArray<TFileSystemEntry>;
begin
  Result := FInner.ListDirectory(Path);
end;

procedure TPlainFs.CreateDirectory(const Path: string; Recursive: Boolean);
begin
  FInner.CreateDirectory(Path, Recursive);
end;

procedure TPlainFs.RemoveDirectory(const Path: string);
begin
  FInner.RemoveDirectory(Path);
end;

procedure TPlainFs.RemoveFile(const Path: string);
begin
  if Path.EndsWith('locked') then
  begin
    var E := EInOutError.Create('SHOWS THE PATH: ' + Path);
    E.ErrorKind := TIOErrorKind.ekPermissionDenied;
    E.ErrorCode := 13;
    raise E;
  end;
  if Assigned(FOnRemove) then
    FOnRemove();
  FInner.RemoveFile(Path);
end;

procedure TPlainFs.Rename(const OldPath, NewPath: string);
begin
  FInner.Rename(OldPath, NewPath);
end;

procedure TPlainFs.CopyFile(const Source, Dest: string);
begin
  FInner.CopyFile(Source, Dest);
end;

procedure TPlainFs.SetTime(const Path: string; Kind: TFileTimeKind; const Nanos: Int64);
begin
  FInner.SetTime(Path, Kind, Nanos);
end;

procedure TPlainFs.SetReadOnly(const Path: string; ReadOnly: Boolean);
begin
  FInner.SetReadOnly(Path, ReadOnly);
end;

function TPlainFs.Canonicalize(const Path: string): string;
begin
  Result := FInner.Canonicalize(Path);
end;

procedure TPlainFs.CreateSymLink(const Path, Target: string);
begin
  FInner.CreateSymLink(Path, Target);
end;

function TPlainFs.ReadLink(const Path: string): string;
begin
  Result := FInner.ReadLink(Path);
end;

procedure TPlainFs.CreateHardLink(const Path, Target: string);
begin
  FInner.CreateHardLink(Path, Target);
end;

constructor TOwnScope.Create(const Inner: IDirectoryScope);
begin
  inherited Create;
  FInner := Inner;
  Inc(Open);
  if Open > Most then
    Most := Open;
end;

function TOwnScope.OpenFile(const Name: string; Mode: TFileOpenMode): IFileHandle;
begin
  Result := FInner.OpenFile(Name, Mode);
end;

function TOwnScope.CreateNewFile(
  const Name: string;
  const Permissions: TFilePermissions
): IFileHandle;
begin
  Result := FInner.CreateNewFile(Name, Permissions);
end;

function TOwnScope.OpenScope(const Name: string): IDirectoryScope;
begin
  Result := TOwnScope.Create(FInner.OpenScope(Name));
end;

function TOwnScope.GetInfo(const Name: string; FollowLink: Boolean): TFileSystemInfo;
begin
  Result := FInner.GetInfo(Name, FollowLink);
end;

function TOwnScope.ListDirectory(const Name: string): TArray<TFileSystemEntry>;
begin
  Result := FInner.ListDirectory(Name);
end;

procedure TOwnScope.CreateDirectory(const Name: string; Recursive: Boolean);
begin
  FInner.CreateDirectory(Name, Recursive);
end;

procedure TOwnScope.CreateNewDirectory(const Name: string; const Permissions: TFilePermissions);
begin
  FInner.CreateNewDirectory(Name, Permissions);
end;

procedure TOwnScope.RemoveDirectory(const Name: string);
begin
  FInner.RemoveDirectory(Name);
end;

procedure TOwnScope.RemoveFile(const Name: string);
begin
  FInner.RemoveFile(Name);
end;

procedure TOwnScope.Rename(const OldName, NewName: string);
begin
  FInner.Rename(OldName, NewName);
end;

procedure TOwnScope.SetTime(const Name: string; Kind: TFileTimeKind; const Nanos: Int64);
begin
  FInner.SetTime(Name, Kind, Nanos);
end;

procedure TOwnScope.SetPermissions(const Name: string; const Permissions: TFilePermissions);
begin
  FInner.SetPermissions(Name, Permissions);
end;

procedure TOwnScope.SetOwner(
  const Name: string;
  const UserId, GroupId: Int64;
  FollowLink: Boolean
);
begin
  FInner.SetOwner(Name, UserId, GroupId, FollowLink);
end;

procedure TOwnScope.CreateSymLink(const Name, Target: string);
begin
  FInner.CreateSymLink(Name, Target);
end;

function TOwnScope.ReadLink(const Name: string): string;
begin
  Result := FInner.ReadLink(Name);
end;

procedure TOwnScope.CreateHardLink(const Name, Target: string);
begin
  FInner.CreateHardLink(Name, Target);
end;

function TOwnScope.IsRaceFree: Boolean;
begin
  Result := False;
end;

procedure TOwnScope.Close;
begin
  Dec(Open);
  FInner.Close;
end;

function TOwnScopesFs.OpenScope(const Path: string; Links: TScopeLinks): IDirectoryScope;
begin
  Result := TOwnScope.Create(FInner.OpenScope(Path, Links));
end;

var
  Output: string;

procedure Say(const Line: string);
begin
  Output := Output + Line + #10;
end;

// Everything below Name, each entry with its path.
function Below(const S: TDirectoryScope; const Name: string): string;
begin
  Result := '';
  for var Entry in S.GetEntries(Name) do
  begin
    var Path := Entry.Name;
    if Name <> '.' then
      Path := Name + '/' + Path;
    Result := Result + ' ' + Path;
    if Entry.Kind = TFileKind.fkDirectory then
      Result := Result + Below(S, Path);
  end;
end;

procedure Attempt(
  const S: TDirectoryScope;
  const Name: string;
  Options: TDeleteTreeOptions = []
);
begin
  var Line := Name + ' -> ';
  try
    S.DeleteTree(Name, Options);
    Line := Line + 'done';
  except
    on E: EInOutError do
      Line := Line + E.ClassName + ' ' + E.ErrorKind.ToString + ': ' + E.Message;
    on E: EArgumentException do
      Line := Line + E.ClassName + ': ' + E.Message;
  end;
  Say(Line);
end;

// The cases for each rule, in the new directory Root/<rule>.
procedure DeleteTrees(const Root: string);
begin
  for var Links in [TScopeLinks.InsideOnly, TScopeLinks.NoLinks, TScopeLinks.FollowOutside] do
  begin
    Say('=== ' + Links.ToString);
    var Place := Root + '/' + Links.ToString;
    TDirectory.CreateDirectory(Place + '/in');
    TDirectory.CreateDirectory(Place + '/out/sub');
    var Outside := TDirectoryScope.Create(Place + '/out');
    Outside.WriteAllText('secret', 'outside');
    Outside.WriteAllText('sub/f', 'outside');
    var S := TDirectoryScope.Create(Place + '/in', Links);

    S.CreateDirectory('kept/sub');
    S.WriteAllText('kept/f', 'kept');
    S.CreateSymLink('to-out', '../out');
    S.CreateSymLink('to-kept', 'kept');

    // Links in the tree go, and not what they lead to
    S.CreateDirectory('t/a/b/c');
    S.CreateDirectory('t/empty');
    S.WriteAllText('t/f', '');
    S.WriteAllText('t/a/b/f', '');
    S.CreateSymLink('t/out', '../../out');
    S.CreateSymLink('t/a/out-file', '../../../out/secret');
    S.CreateSymLink('t/a/kept', '../../kept');
    S.CreateSymLink('t/a/nothing', 'none');
    S.CreateSymLink('t/a/itself', '..');
    Attempt(S, 't');
    Attempt(S, 't');

    // A link itself, a file, a directory in another
    S.CreateSymLink('l', '../out');
    Attempt(S, 'l/');
    S.WriteAllText('f', '');
    Attempt(S, 'f');
    S.CreateDirectory('x/y/z');
    Attempt(S, 'x//y/');
    S.CreateDirectory('x/y');
    Attempt(S, 'x/../x/./y');
    Attempt(S, './x');

    // Links on the way
    Attempt(S, 'to-out/sub');
    Attempt(S, 'to-out/secret');
    S.CreateDirectory('kept/sub/below');
    Attempt(S, 'to-kept/sub');
    S.CreateDirectory('kept/sub');

    // Names that are no entry in it
    Attempt(S, '');
    Attempt(S, '.');
    Attempt(S, 'kept/.');
    Attempt(S, 'kept/..');
    Attempt(S, '/kept');
    Attempt(S, '/');
    Attempt(S, '../out');
    Attempt(S, 'kept/../../out');
    Attempt(S, 'kept/f/x');
    Attempt(S, 'none/x');

    // Deeper than the directories that are kept open
    var Deep := 'deep';
    for var I := 1 to 20 do
    begin
      Deep := Deep + '/d';
      S.CreateDirectory(Deep);
      S.WriteAllText(Deep + '/f', '');
    end;
    Attempt(S, 'deep', [TDeleteTreeOption.CrossMounts]);

    Say('inside' + Below(S, '.'));
    Say('outside' + Below(Outside, '.') + ' ' + Outside.ReadAllText('secret'));
  end;
end;

// What an installed file system with mounts and failures shows.
procedure DeleteOnDisks(const S: TDirectoryScope);

  procedure Fill;
  begin
    S.CreateDirectory('t/a/disk/sub');
    S.WriteAllText('t/a/disk/f', '');
    S.WriteAllText('t/a/f', '');
    S.CreateDirectory('t/z');
    S.WriteAllText('t/z/f', '');
  end;

begin
  Fill;
  Attempt(S, 't');
  Say(Below(S, '.'));
  Attempt(S, 't/a/disk');
  Say(Below(S, '.'));
  // Within the other file system nothing is crossed
  Attempt(S, 't/a/disk/sub');
  Fill;
  Attempt(S, 't', [TDeleteTreeOption.CrossMounts]);
  Say(Below(S, '.'));

  // The first failure is told and the rest goes
  S.DeleteDirectory('t/a/disk');
  S.CreateDirectory('t/b/c');
  S.WriteAllText('t/b/c/locked', '');
  S.WriteAllText('t/b/f', '');
  S.WriteAllText('t/z', '');
  Attempt(S, 't');
  Say(Below(S, '.'));
end;

begin
  if ParamCount > 0 then
  begin
    DeleteTrees(ParamStr(1));
    Write(Output);
    Exit;
  end;
  TFileSystem.Install(TMemoryFileSystem.Create('/'));
  DeleteTrees('/work');
  var Expected := Output;
  Write(Output);

  // The same without IFileSystemScopes
  Output := '';
  TFileSystem.Install(TPlainFs.Create(TMemoryFileSystem.Create('/')));
  DeleteTrees('/work');
  WriteLn('=== the same without IFileSystemScopes: ', Output = Expected);

  WriteLn('=== disks');
  Output := '';
  TFileSystem.Install(TPlainFs.Create(TMemoryFileSystem.Create('/')));
  DeleteOnDisks(TDirectoryScope.Create('/'));
  Write(Output);

  // The scopes of a program go through no link on the way under FollowOutside, and few are open
  WriteLn('=== own scopes');
  Output := '';
  TFileSystem.Install(TOwnScopesFs.Create(TMemoryFileSystem.Create('/')));
  DeleteTrees('/work');
  var Lines := Output.Split([#10]);
  var Others := Expected.Split([#10]);
  for var I := 0 to High(Lines) do
    if Lines[I] <> Others[I] then
      WriteLn(Lines[I], #10'  not ', Others[I]);
  WriteLn(TOwnScope.Most, ' ', TOwnScope.Open);

  // What another program takes away meanwhile is no failure, also where a directory that was
  // closed is to be reached again
  WriteLn('=== taken away');
  Output := '';
  var FS := TPlainFs.Create(TMemoryFileSystem.Create('/'));
  TFileSystem.Install(FS);
  var S := TDirectoryScope.Create('/');
  var Deep: string := 't';
  for var I := 1 to 20 do
    Deep := Deep + '/d';
  S.CreateDirectory(Deep);
  S.WriteAllText(Deep + '/f', '');
  FS.OnRemove :=
    procedure
    begin
      FS.OnRemove := nil;
      FS.Rename('/t', '/taken');
    end;
  Attempt(S, 't');
  Write(Output);
  WriteLn(S.Exists('t'), ' ', S.Exists('taken' + Copy(Deep, 2, MaxInt) + '/f'));

  // A file that became a directory after it was listed goes as one
  WriteLn('=== replaced');
  Output := '';
  FS := TPlainFs.Create(TMemoryFileSystem.Create('/'));
  TFileSystem.Install(FS);
  S := TDirectoryScope.Create('/');
  S.CreateDirectory('t');
  S.WriteAllText('t/a', '');
  S.WriteAllText('t/b', '');
  FS.OnRemove :=
    procedure
    begin
      FS.OnRemove := nil;
      for var Path in ['/t/a', '/t/b'] do
      begin
        FS.FInner.RemoveFile(Path);
        FS.CreateDirectory(Path + '/sub', True);
      end;
    end;
  Attempt(S, 't');
  Write(Output);
  WriteLn(S.Exists('t'));

  // A cancellation leaves the rest
  WriteLn('=== canceled');
  FS := TPlainFs.Create(TMemoryFileSystem.Create('/'));
  TFileSystem.Install(FS);
  S := TDirectoryScope.Create('/');
  S.CreateDirectory('t');
  for var I := 1 to 5 do
    S.WriteAllText('t/f' + I.ToString, '');
  var Removed := 0;
  try
    TTask.Group(
      procedure(G: TTaskGroup)
      begin
        FS.OnRemove :=
          procedure
          begin
            if Removed = 2 then
              G.Cancel;
            TTask.CheckCanceled;
            Inc(Removed);
          end;
        S.DeleteTree('t');
      end
    );
    WriteLn('not canceled');
  except
    on E: ECanceledError do
      WriteLn(E.ClassName);
  end;
  WriteLn(Removed, ' ', Length(S.GetEntries('t')));
end.
