// puy-test: test-fs, clock=42
program DirectoryScopeNoLinks;

// The names of TDirectoryScope on a host without links, which is the browser's file system in
// memory: the same names as in directory_scope.pas, with the same results as in
// TMemoryFileSystem. crates/puy-playground/js/test.mjs runs this program in the browser runtime
// too, and expects the same output.

uses
  System.SysUtils, System.Classes, System.IOUtils, Puy.Paths, Puy.Testing;

const
  Root = '/scope';

var
  Output: string;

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
  if E.Message.Contains(Root) then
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

// Root/in is the directory held open, Root/out is outside.
procedure MakeTree;
begin
  if TDirectory.Exists(Root) then
    TDirectory.Delete(Root, True);
  TDirectory.CreateDirectory(Root + '/in/sub/deep');
  TDirectory.CreateDirectory(Root + '/out');
  TFile.WriteAllText(Root + '/out/secret', 'SECRET');
  TFile.WriteAllText(Root + '/in/a.txt', 'a');
  TFile.WriteAllText(Root + '/in/sub/b.txt', 'b');
end;

function Tree(const Path: string): string;
begin
  Result := '';
  for var Entry in TDirectoryScope.Create(Path).GetEntries('.') do
  begin
    if Result <> '' then
      Result := Result + ' ';
    Result := Result + Entry.Name;
    if Entry.Kind = TFileKind.fkDirectory then
      Result := Result + '(' + Tree(Path + '/' + Entry.Name) + ')';
  end;
end;

procedure Run(Links: TScopeLinks);
begin
  Say('=== ' + Links.ToString);
  MakeTree;
  var S := TDirectoryScope.Create(Root + '/in', Links);
  Say('race free: ' + S.IsRaceFree.ToString);
  for var Name in ['a.txt', 'sub/b.txt', './/sub/b.txt/', 'sub/../a.txt', 'sub/deep/../../a.txt',
      'sub/./b.txt', 'a.txt/.', 'a.txt/x', 'none', 'none/x', 'none/../a.txt', '.', 'sub', '..',
      '../in/a.txt', 'sub/../../out/secret', '/a.txt', ''] do
  begin
    // The file system goes through the name by itself, with its own error for a file on the way
    if (Links = TScopeLinks.FollowOutside) and (Name = 'a.txt/x') then
      Continue;
    Attempt('read ' + Name, function: string begin Result := S.ReadAllText(Name) end);
    Attempt(
      '  info',
      function: string
      begin
        Result := S.GetInfo(Name, False).Kind.ToString + ' ' + S.Exists(Name).ToString;
      end
    );
  end;
  for var Name in ['new.txt', 'sub/../new2.txt', '../new', 'none/new', '.', 'sub'] do
    Attempt(
      'write ' + Name,
      function: string
      begin
        S.WriteAllText(Name, 'new');
        Result := 'done';
      end
    );
  for var Name in ['fresh', 'a.txt', 'sub', '..'] do
    Attempt(
      'create new ' + Name,
      function: string
      begin
        S.Open(Name, TFileMode.fmCreateNew).Close;
        Result := 'done';
      end
    );
  for var Name in ['x/y/z', 'sub', '.', 'made/../../x', 'sub/../w', '../x'] do
    Attempt(
      'create directory ' + Name,
      function: string
      begin
        S.CreateDirectory(Name);
        Result := 'done';
      end
    );
  for var Name in ['new.txt', 'none', '.', 'sub/..', '../out/secret'] do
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
  for var Pair in ['fresh sub/fresh', 'x sub/x', 'none n', 'a.txt sub/b.txt', 'a.txt ../out/a.txt',
      '../out/secret got', 'a.txt none/a', 'a.txt .', '. new'] do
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
  Attempt(
    'time a.txt',
    function: string
    begin
      S.SetLastWriteInstant('sub/../a.txt', TInstant.FromUnixSeconds(7));
      Result := S.GetInfo('a.txt').Modified.ToString;
    end
  );
  var Sub := S.OpenScope('sub/deep');
  Attempt('nested ../b.txt', function: string begin Result := Sub.ReadAllText('../b.txt') end);
  Attempt('nested .', function: string begin Result := Length(Sub.GetEntries('.')).ToString end);
  for var Name in ['..', 'a.txt', 'none'] do
    Attempt('open ' + Name, function: string begin Result := S.OpenScope(Name).Path end);
  Say(Tree(Root) + ' ' + TFile.ReadAllText(Root + '/out/secret'));
end;

function RunAll: string;
begin
  Output := '';
  for var Links := Low(TScopeLinks) to High(TScopeLinks) do
    Run(Links);
  Result := Output;
end;

begin
  var Host := RunAll;
  Write(Host);
  WriteLn('=== the directory is moved');
  MakeTree;
  var S := TDirectoryScope.Create(Root + '/in');
  TDirectory.Move(Root + '/in', Root + '/moved');
  WriteLn(S.Exists('a.txt'), ' ', S.IsRaceFree);
  WriteLn('=== the same in TMemoryFileSystem');
  TFileSystem.Install(TMemoryFileSystem.Create('/work'));
  WriteLn(RunAll = Host);
end.
