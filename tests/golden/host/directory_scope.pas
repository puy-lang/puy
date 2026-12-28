// puy-test: no-fs, clock=42
program DirectoryScope;

// The names and the links of TDirectoryScope (docs/spec/stdlib/Puy.Paths/TDirectoryScope.md):
// the same cases in TMemoryFileSystem and in a file system without IFileSystemScopes, whose
// results must be equal. crates/puy-testsuite/tests/directory_scope.rs runs this program in a
// directory of the OS, given as its argument, and expects the first part of the same output;
// with a second argument, without FollowOutside. .github/scripts/try-wasi-scopes.py runs it on
// WASI.

uses
  System.SysUtils, System.Classes, System.IOUtils, Puy.Paths, Puy.Testing;

type
  // Without IFileSystemScopes, as one written before it.
  TPlainFs = class(TRefObject, IFileSystem, IFileSystemLinks)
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
    procedure CreateSymLink(const Path, Target: string);
    function ReadLink(const Path: string): string;
    procedure CreateHardLink(const Path, Target: string);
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

var
  Output: string;
  // Where the case works, which no error may show.
  Place: string;
  // How many of the links that MakeAbsoluteLink finds are used.
  AbsoluteLinks: Integer;

procedure Say(const Line: string);
begin
  Output := Output + Line + #10;
end;

// The text of the exception E; not the message of ekOther, which the file systems word.
function Told(const E: Exception; Kind: TIOErrorKind): string;
begin
  Result := E.ClassName + ' ' + Kind.ToString;
  if Kind <> TIOErrorKind.ekOther then
    Result := Result + ': ' + E.Message;
  if E.Message.Replace('\', '/').Contains(Place) then
    Result := Result + ' SHOWS THE PATH: ' + E.Message;
end;

procedure Attempt(const What: string; const Work: TFunc<string>);
begin
  try
    Say(What + ' -> ' + Work());
  except
    on E: EInOutError do
      Say(What + ' -> ' + Told(E, E.ErrorKind));
    on E: EStreamError do
      Say(What + ' -> ' + Told(E, E.ErrorKind));
    on E: EArgumentException do
      Say(What + ' -> ' + E.ClassName + ': ' + E.Message);
  end;
end;

// A link to an absolute path. A WASI host creates none: .github/scripts/try-wasi-scopes.py,
// which runs this program there, has made some, `absolute-1` and so on.
procedure MakeAbsoluteLink(const Root: string);
begin
  try
    TFile.CreateSymLink(Root + '/in/abs', Root + '/in/a.txt');
  except
    on E: EInOutError do
    begin
      if E.ErrorKind <> TIOErrorKind.ekPermissionDenied then
        raise;
      Inc(AbsoluteLinks);
      TDirectoryScope.Create(Root).Move('absolute-' + AbsoluteLinks.ToString, 'in/abs');
    end;
  end;
end;

// Root/in is the directory held open, Root/out is outside.
procedure MakeTree(const Root: string);
begin
  for var Name in ['in', 'out'] do
    if TDirectory.Exists(Root + '/' + Name) then
      TDirectory.Delete(Root + '/' + Name, True);
  TDirectory.CreateDirectory(Root + '/in/sub/deep');
  TDirectory.CreateDirectory(Root + '/out');
  TFile.WriteAllText(Root + '/out/secret', 'SECRET');
  TFile.WriteAllText(Root + '/in/a.txt', 'a');
  TFile.WriteAllText(Root + '/in/sub/b.txt', 'b');
  TFile.CreateSymLink(Root + '/in/latest', 'a.txt');
  TFile.CreateSymLink(Root + '/in/sub/deep/up', '../../a.txt');
  TFile.CreateSymLink(Root + '/in/to-dir', 'sub/deep/..');
  TFile.CreateSymLink(Root + '/in/evil', '../out/secret');
  TFile.CreateSymLink(Root + '/in/evil-dir', '../out');
  TFile.CreateSymLink(Root + '/in/chain', 'evil');
  MakeAbsoluteLink(Root);
  TFile.CreateSymLink(Root + '/in/around', '../in/a.txt');
  TFile.CreateSymLink(Root + '/in/loop', 'loop');
  TFile.CreateSymLink(Root + '/in/dangling', 'made-inside');
  // A separator at the end of what a link points to means nothing
  TFile.CreateSymLink(Root + '/in/slash', 'a.txt/');
  TFile.CreateSymLink(Root + '/in/slash-new', 'made-slash/');
  TFile.CreateSymLink(Root + '/in/dangling-out', '../out/made-outside');
end;

// Everything under Path, a link with `@`.
function Tree(const Path: string): string;
begin
  Result := '';
  for var Entry in TDirectoryScope.Create(Path, TScopeLinks.NoLinks).GetEntries('.') do
  begin
    if Result <> '' then
      Result := Result + ' ';
    Result := Result + Entry.Name;
    if Entry.Kind = TFileKind.fkSymLink then
      Result := Result + '@';
    if Entry.Kind = TFileKind.fkDirectory then
      Result := Result + '(' + Tree(Path + '/' + Entry.Name) + ')';
  end;
end;

procedure Names(const Root: string; Links: TScopeLinks);
begin
  MakeTree(Root);
  var S := TDirectoryScope.Create(Root + '/in', Links);
  for var Name in ['a.txt', 'sub/b.txt', './/sub/b.txt/', 'sub/../a.txt', 'sub/deep/../../a.txt',
      'sub/./b.txt', 'a.txt/.', 'a.txt/x', 'none', 'none/x', 'none/../a.txt', '.', 'sub', '..',
      '../in/a.txt', 'sub/../../out/secret', '/a.txt', '', 'latest', 'latest/', 'sub/deep/up',
      'to-dir/b.txt', 'to-dir/../a.txt', 'evil', 'evil-dir/secret', 'sub/../evil-dir/secret',
      'evil-dir/../a.txt', 'chain', 'abs', 'around', 'loop', 'dangling', 'dangling-out',
      'slash'] do
  begin
    // The file system goes through a link by itself, and may want a directory for the separator
    if (Links = TScopeLinks.FollowOutside) and (Name = 'slash') then
      Continue;
    Attempt('read ' + Name, function: string begin Result := S.ReadAllText(Name) end);
    // What an operation on a link itself finds
    Attempt(
      '  info',
      function: string
      begin
        Result := S.GetInfo(Name, False).Kind.ToString + ' ' + S.Exists(Name).ToString + ' ' +
            S.GetInfo(Name).Kind.ToString;
      end
    );
  end;
end;

// The words of the errors that the lookup of a name finds itself.
procedure Words(const Root: string);
begin
  MakeTree(Root);
  var S := TDirectoryScope.Create(Root + '/in');
  // 60 links, though no more than 30 in one part
  S.CreateSymLink('d0', '.');
  S.CreateSymLink('f0', 'a.txt');
  for var I := 1 to 29 do
  begin
    S.CreateSymLink('d' + I.ToString, 'd' + (I - 1).ToString);
    S.CreateSymLink('f' + I.ToString, 'f' + (I - 1).ToString);
  end;
  Say(S.ReadAllText('d5/f29'));
  for var Name in ['loop', 'a.txt/x', 'latest/x', 'd29/f29'] do
    try
      S.GetInfo(Name);
    except
      on E: EInOutError do
        Say(E.Message);
    end;
  try
    S.GetSymLinkTarget('a.txt');
  except
    on E: EInOutError do
      Say(E.Message);
  end;
  S.Close;
  try
    S.GetEntries('.');
  except
    on E: EInvalidOperation do
      Say(E.Message.Replace(Root, ''));
  end;
end;

procedure Changes(const Root: string; Links: TScopeLinks);
begin
  MakeTree(Root);
  var S := TDirectoryScope.Create(Root + '/in', Links);
  for var Name in ['new.txt', 'latest', 'to-dir/new.txt', 'evil', 'evil-dir/new', 'dangling',
      'dangling-out', '../new', 'none/new', '.', 'sub', 'slash-new'] do
  begin
    if (Links = TScopeLinks.FollowOutside) and (Name = 'slash-new') then
      Continue;
    Attempt(
      'write ' + Name,
      function: string
      begin
        S.WriteAllText(Name, 'new');
        Result := 'done';
      end
    );
  end;
  for var Name in ['fresh', 'a.txt', 'evil', 'dangling-out', 'evil-dir/fresh', 'sub', '..'] do
    Attempt(
      'create new ' + Name,
      function: string
      begin
        S.Open(Name, TFileMode.fmCreateNew).Close;
        Result := 'done';
      end
    );
  // `made/../../x` creates `made` before it meets the `..` that leads out
  for var Name in ['x/y/z', 'sub', '.', 'to-dir/x', 'made/../../x', 'sub/../w', 'evil-dir', 'evil-dir/x',
      '../x', 'a.txt', 'a.txt/x'] do
  begin
    // The file system creates them all by itself, with its own error for a file on the way
    if (Links = TScopeLinks.FollowOutside) and Name.StartsWith('a.txt') then
      Continue;
    Attempt(
      'create directory ' + Name,
      function: string
      begin
        S.CreateDirectory(Name);
        Result := 'done';
      end
    );
  end;
  Attempt(
    'create directory in a link to nothing',
    function: string
    begin
      S.CreateSymLink('empty', 'no-such');
      S.CreateDirectory('empty/x');
      Result := 'done';
    end
  );
  for var Name in ['link', 'evil-dir/link', 'a.txt', '../link', 'none/link', '.'] do
    Attempt(
      'create link ' + Name,
      function: string
      begin
        S.CreateSymLink(Name, 'sub/b.txt');
        Result := S.GetSymLinkTarget(Name).Replace('\', '/');
      end
    );
  for var Name in ['evil-dir/secret', 'latest', 'evil', 'evil-dir', 'none', '.', 'sub/..',
      'to-dir/new.txt', '../out/secret'] do
    Attempt(
      'delete ' + Name,
      function: string
      begin
        S.DeleteFile(Name);
        Result := 'done';
      end
    );
  for var Name in ['x/y/z', 'none', '..', 'a.txt/..', 'sub', 'a.txt'] do
    Attempt(
      'delete directory ' + Name,
      function: string
      begin
        S.DeleteDirectory(Name);
        Result := 'done';
      end
    );
  for var Pair in ['chain sub/chain', 'x sub/x', 'none n', 'a.txt sub/b.txt', 'a.txt ../out/a.txt',
      '../out/secret got', '../out/secret a.txt', 'a.txt none/a', 'a.txt .', 'a.txt sub/..',
      '. new'] do
  begin
    var Ends := Pair.Split([' ']);
    Attempt(
      'move ' + Pair,
      function: string
      begin
        S.Move(Ends[0], Ends[1]);
        Result := 'done';
      end
    );
  end;
  // Each OS has its own error for this
  try
    S.Move('sub', 'sub/deep/x');
    Say('moved into itself');
  except
    on E: EInOutError do
      if E.Message.Replace('\', '/').Contains(Place) then
        Say('SHOWS THE PATH: ' + E.Message)
      else
        Say('not moved into itself');
  end;
  Attempt(
    'time latest',
    function: string
    begin
      S.SetLastWriteInstant('sub/deep/up', TInstant.FromUnixSeconds(7));
      Result := S.GetInfo('a.txt').Modified.ToString;
    end
  );
  Attempt(
    'time abs',
    function: string
    begin
      S.SetLastWriteInstant('abs', TInstant.FromUnixSeconds(8));
      Result := S.GetInfo('a.txt').Modified.ToString;
    end
  );
  Say('in: ' + Tree(Root + '/in'));
  Say('out: ' + Tree(Root + '/out'));
  // Only FollowOutside may have changed what is outside
  if Links <> TScopeLinks.FollowOutside then
    Say(TFile.ReadAllText(Root + '/out/secret'));
end;

// Hard links: both names are in the directory, and a link at the target gets the name itself.
procedure HardLinks(const Root: string; Links: TScopeLinks);
begin
  MakeTree(Root);
  var S := TDirectoryScope.Create(Root + '/in', Links);
  for var Pair in ['h a.txt', 'sub/h sub/deep/../b.txt', 'l latest', 'e evil', 'a.txt sub/b.txt',
      'evil a.txt', 'd sub', 'n none', 'none/n a.txt', 'n none/a.txt', 'to-dir/t to-dir/b.txt',
      'got ../out/secret', '../out/put a.txt', 'got evil-dir/secret', 'evil-dir/put a.txt', '. a.txt',
      'n .', 'n sub/..'] do
  begin
    var Ends := Pair.Split([' ']);
    Attempt(
      'hard link ' + Pair,
      function: string
      begin
        S.CreateHardLink(Ends[0], Ends[1]);
        Result := S.GetInfo(Ends[0], False).Kind.ToString;
      end
    );
  end;
  // One file with two names
  S.WriteAllText('h', 'through h');
  S.DeleteFile('h');
  Say(S.ReadAllText('a.txt'));
  Say('in: ' + Tree(Root + '/in'));
  Say('out: ' + Tree(Root + '/out'));
end;

procedure Scopes(const Root: string; Links: TScopeLinks);
begin
  MakeTree(Root);
  var S := TDirectoryScope.Create(Root + '/in', Links);
  // A scope in a scope stays in its own directory, though its parent may go further
  var Sub := S.OpenScope('sub/deep');
  Attempt('nested ../b.txt', function: string begin Result := Sub.ReadAllText('../b.txt') end);
  Attempt('nested up', function: string begin Result := Sub.ReadAllText('up') end);
  for var Name in ['to-dir', '.', 'evil-dir', '..', 'a.txt', 'none'] do
    Attempt(
      'open ' + Name,
      function: string
      begin
        Result := Length(S.OpenScope(Name).GetEntries('.')).ToString;
      end
    );
  Attempt('list a.txt', function: string begin Result := Length(S.GetEntries('a.txt')).ToString end);
  Attempt('list none', function: string begin Result := Length(S.GetEntries('none')).ToString end);
  // The ways of TFile.Open
  for var Mode := Low(TFileMode) to High(TFileMode) do
    for var Name in ['a.txt', 'made-' + Mode.ToString] do
      Attempt(
        Mode.ToString + ' ' + Name,
        function: string
        begin
          S.WriteAllText('a.txt', 'old');
          var F := S.Open(Name, Mode);
          F.WriteText('X');
          F.Close;
          Result := S.ReadAllText(Name) + ' ' + F.FileName;
          S.DeleteFile(Name);
        end
      );
  // What is open stays open when the directory is closed
  S.WriteAllText('open.txt', 'open');
  var F := S.OpenRead('open.txt');
  S.Close;
  S.Close;
  Say(F.Size.ToString + ' ' + Sub.GetEntries('.')[0].Name);
end;

function Run(const Root: string): string;
begin
  Output := '';
  Place := Root;
  for var Links := Low(TScopeLinks) to High(TScopeLinks) do
  begin
    // Without what the OS does by itself with the links, which differs on Windows
    if (ParamCount > 1) and (Links = TScopeLinks.FollowOutside) then
      Continue;
    Say('=== ' + Links.ToString);
    Names(Root, Links);
    Changes(Root, Links);
    HardLinks(Root, Links);
    Scopes(Root, Links);
  end;
  Say('=== the words of the errors');
  Words(Root);
  Result := Output;
end;

begin
  if ParamCount > 0 then
  begin
    Write(Run(ParamStr(1)));
    Exit;
  end;
  TFileSystem.Install(TMemoryFileSystem.Create('/work'));
  var Memory := Run('/work');
  Write(Memory);
  WriteLn('=== the same without IFileSystemScopes');
  TFileSystem.Install(TPlainFs.Create(TMemoryFileSystem.Create('/work')));
  WriteLn(Run('/work') = Memory);
end.
