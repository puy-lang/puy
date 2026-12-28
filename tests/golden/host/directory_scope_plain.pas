// puy-test: test-fs, clock=42
program DirectoryScopePlain;

// TDirectoryScope on file systems that lack something: the host's of this test holds no directory
// open and has no links (as the browser's), and an installed one has only IFileSystem. Then what
// TMemoryFileSystem does while the directory is open.

uses
  System.SysUtils, System.Classes, System.IOUtils, Puy.Paths, Puy.Testing;

type
  // Only the methods of IFileSystem.
  TPlainFs = class(TRefObject, IFileSystem)
  private
    FInner: TMemoryFileSystem;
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

procedure Attempt(const What: string; const Work: TProc);
begin
  try
    Work();
    WriteLn(What, ': done');
  except
    on E: EInOutError do
      WriteLn(What, ': ', E.ClassName, ' ', E.ErrorKind, ': ', E.Message);
    on E: ENotSupportedException do
      WriteLn(What, ': ', E.ClassName, ' ', E.ErrorKind, ': ', E.Message);
    on E: EArgumentException do
      WriteLn(What, ': ', E.ClassName, ': ', E.Message);
    on E: EInvalidOperation do
      WriteLn(What, ': ', E.ClassName, ': ', E.Message);
  end;
end;

const
  Mine = [TFilePermission.fpOwnerRead, TFilePermission.fpOwnerWrite];

procedure UseAll(const S: TDirectoryScope);
begin
  WriteLn(S.Path, ' ', S.Links, ' ', S.IsRaceFree);
  S.CreateDirectory('a/b');
  S.WriteAllText('a/b/c.txt', 'text');
  S.WriteAllBytes('a/raw', [1, 2, 3]);
  WriteLn(S.ReadAllText('a/b/../b/c.txt'), ' ', Length(S.ReadAllBytes('a/raw')));
  S.Move('a/raw', 'moved');
  for var Entry in S.OpenScope('a').GetEntries('.') do
    WriteLn(Entry.Name);
end;

procedure Refused(const S: TDirectoryScope);
begin
  Attempt('out', procedure begin S.OpenRead('./../work/a') end);
  Attempt('link', procedure begin S.CreateSymLink('l', 'a') end);
  Attempt('read link', procedure begin S.GetSymLinkTarget('moved') end);
  Attempt('permissions', procedure begin S.SetPermissions('moved', Mine) end);
  Attempt('owner', procedure begin S.SetOwner('moved', 1, 1) end);
  Attempt('new file', procedure begin S.CreateNew('n', Mine) end);
  Attempt('new directory', procedure begin S.CreateNewDirectory('n', Mine) end);
  WriteLn(S.Exists('n'));
end;

begin
  WriteLn('host');
  TDirectory.CreateDirectory('d');
  var Host := TDirectoryScope.Create('d');
  UseAll(TDirectoryScope.Create('d/.'));
  Refused(Host);
  // The directory stays where it was found
  TDirectory.SetCurrentDirectory('/tmp');
  WriteLn(Host.ReadAllText('a/b/c.txt'));
  Attempt('missing', procedure begin TDirectoryScope.Create('none') end);
  Attempt('empty', procedure begin TDirectoryScope.Create('') end);
  Attempt('a file', procedure begin TDirectoryScope.Create('/work/d/moved') end);

  WriteLn('only IFileSystem');
  var Memory := TMemoryFileSystem.Create('/work');
  TFileSystem.Install(TPlainFs.Create(Memory));
  UseAll(TDirectoryScope.Create('/'));
  var Plain := TDirectoryScope.Create('.');
  Refused(Plain);
  // A link that cannot be read is not gone through, and `\` cannot hide a `..` from the check
  Memory.CreateSymLink('/work/link', 'a');
  Attempt('through a link', procedure begin Plain.GetEntries('link') end);
  Attempt('backslash', procedure begin Plain.OpenRead('..\moved') end);
  // It goes on with the file system it was opened in
  TFileSystem.Uninstall;
  WriteLn(TDirectory.Exists('a'), ' ', Plain.Exists('link', False));

  WriteLn('memory');
  TFileSystem.Install(Memory);
  Memory.CreateDirectory('/data/sub', True);
  Memory.CreateSymLink('/to-data', 'data/sub/..');
  var S := TDirectoryScope.Create('/to-data');
  WriteLn(S.Path, ' ', S.IsRaceFree, ' ',
    TDirectoryScope.Create('/data', TScopeLinks.FollowOutside).IsRaceFree);
  var Sub := S.OpenScope('sub');
  WriteLn(Sub.Path, ' ', Sub.Links);
  // It is the directory itself, which stays open when it is moved
  TDirectory.Move('/data', '/other');
  TDirectory.CreateDirectory('/data/sub');
  S.WriteAllText('f', 'moved with it');
  Sub.WriteAllText('g', '');
  WriteLn(TFile.ReadAllText('/other/f'), ' ', TFile.Exists('/other/sub/g'), ' ',
    TFile.Exists('/data/f'));
  // Its files are those of the whole file system
  WriteLn(S.GetInfo('f').Inode = TFile.GetInfo('/other/f').Inode, ' ',
    S.GetInfo('f').Inode <> TFile.GetInfo('/other/sub/g').Inode);
  S.CreateNew('private', Mine).Close;
  S.CreateNewDirectory('mine', Mine);
  S.SetOwner('private', 5, -1);
  WriteLn(TFile.GetPermissions('/other/private') = Mine, ' ', TFile.GetInfo('/other/mine').Kind, ' ',
    TFile.GetInfo('/other/private').UserId);
  // The working directory is protected from inside a scope too
  var Root := TDirectoryScope.Create('/');
  Attempt('delete the working directory', procedure begin Root.DeleteDirectory('work') end);
  Attempt('move the working directory', procedure begin Root.Move('work', 'w') end);

  WriteLn('text');
  S.WriteAllText('utf16', 'ü', TEncoding.Unicode);
  WriteLn(Length(S.ReadAllBytes('utf16')), ' ', S.ReadAllText('utf16') = 'ü', ' ',
    S.ReadAllText('utf16', TEncoding.Unicode) = 'ü');
  // The order of the code points, not of the UTF-16 code units
  for var Name in ['zz', #$FF5E'z', #$D83D#$DE00'z', 'BB', 'aa'] do
    S.WriteAllText('order-' + Name, '');
  for var Entry in S.GetEntries('.') do
    if Entry.Name.StartsWith('order-') then
      Write(Entry.Name, ' ');
  WriteLn;

  WriteLn('closed');
  var F := S.OpenRead('f');
  WriteLn(F.FileName, ' ', F.Handle = nil);
  S.Close;
  WriteLn(F.Size, ' ', Sub.Exists('g'));
  Attempt('exists', procedure begin S.Exists('f') end);
  Attempt('open', procedure begin S.OpenRead('f') end);
  Attempt('scope', procedure begin S.OpenScope('sub') end);
end.
