// puy-test: test-fs, clock=1781000000000000000
program TarExtract;

// TTarReader.ExtractAll and TTarWriter.AddDirectoryContents on TMemoryFileSystem, which keeps
// permissions, owners and links on every target (spec/stdlib/Puy.Tar/README.md 3, 5): what is
// restored with and without the options, files replaced and not written through, the names and
// links that are refused, and the filter.
uses
  Puy.Tar,
  Puy.Testing,
  System.Classes,
  System.IOUtils,
  System.SysUtils;

function EntryOf(Kind: TTarEntryKind; const Name: string; const LinkTarget: string = ''): TTarEntry;
begin
  Result := Default(TTarEntry);
  Result.Kind := Kind;
  Result.Name := Name;
  Result.LinkTarget := LinkTarget;
  Result.Permissions := [Low(TFilePermission)..High(TFilePermission)];
  Result.UserId := 5;
  Result.GroupId := 6;
  Result.Modified := TInstant.FromUnixSeconds(1000000000);
end;

function Archive(const Entries: array of TTarEntry): TStream;
begin
  var S := TBytesStream.Create;
  var W := TTarWriter.Create(S);
  for var Item in Entries do
  begin
    var E := Item;
    if E.Kind = TTarEntryKind.RegularFile then
      E.Size := Length(E.Name);
    W.AddEntry(E, TStringStream.Create(E.Name));
  end;
  W.Close;
  S.Position := 0;
  Result := S;
end;

procedure ShowTree(const Dir: string);
begin
  for var Name in TDirectory.GetFileSystemEntries(Dir) do
  begin
    var Info := TFile.GetInfo(Name, False);
    var Mode := '';
    for var P := High(TFilePermission) downto Low(TFilePermission) do
      if P in Info.Permissions then
        Mode := Mode + '1'
      else
        Mode := Mode + '0';
    Write('  ', Name.Replace('\', '/'), ' ', Mode, ' ', Info.UserId, ':', Info.GroupId);
    if Info.Modified = 1000000000000000000 then
      Write(' old')
    else
      Write(' new');
    case Info.Kind of
      TFileKind.fkSymLink: WriteLn(' -> ', TFile.GetSymLinkTarget(Name));
      TFileKind.fkDirectory:
      begin
        WriteLn;
        ShowTree(Name);
      end;
    else
    begin
      Write(' "', TFile.ReadAllText(Name), '"');
      if Info.LinkCount > 1 then
        Write(' ', Info.LinkCount, ' names');
      WriteLn;
    end;
    end;
  end;
end;

procedure Extract(const Title: string; const Entries: array of TTarEntry; const Path: string);
begin
  Write(Title, ': ');
  try
    TTarReader.Create(Archive(Entries)).ExtractAll(Path);
    WriteLn('ok');
  except
    on E: Exception do
      WriteLn(E.ClassName, ': ', E.Message);
  end;
end;

const
  AFile = TTarEntryKind.RegularFile;
  ADir = TTarEntryKind.Directory;
  ALink = TTarEntryKind.SymLink;
  AHard = TTarEntryKind.HardLink;

begin
  TFileSystem.Install(TMemoryFileSystem.Create);
  TFile.WriteAllText('outside', 'safe');

  // The safe part of the permissions; the time of a directory after what goes into it. A hard
  // link is another name of the file, and a copy of a link
  var Tree: TArray<TTarEntry> := [
    EntryOf(ADir, './'),
    EntryOf(ADir, './d'),
    EntryOf(AFile, 'd/f'),
    EntryOf(AFile, 'made/on/the/way'),
    EntryOf(ALink, 'd/link', '/outside'),
    EntryOf(AHard, 'd/hard', './d/f'),
    EntryOf(AHard, 'hardlink', 'd/link')
  ];
  Extract('tree', Tree, 'out');
  ShowTree('out');
  WriteLn('root old: ', TFile.GetInfo('out').Modified = 1000000000000000000);

  WriteLn('all permissions and the owner:');
  TTarReader.Create(Archive(Tree)).ExtractAll(
    'all',
    [TTarExtractOption.AllPermissions, TTarExtractOption.Owner]
  );
  ShowTree('all');

  // Extracted again over itself: links and files are replaced, not written through
  TFile.WriteAllText('out/d/f', 'changed');
  Extract('a file for a link', [EntryOf(AFile, 'd/link'), EntryOf(AFile, 'd/f')], 'out');
  Extract('a directory for a link', [EntryOf(ADir, 'hardlink')], 'out');
  Extract('a link for a file', [EntryOf(ALink, 'd/f', 'x')], 'out');
  ShowTree('out');
  WriteLn('outside: ', TFile.ReadAllText('outside'));

  WriteLn('hard links:');
  var Linked: TArray<TTarEntry> := [
    EntryOf(AFile, 'x/a'),
    EntryOf(AHard, 'x/b', 'x/a'),
    EntryOf(AHard, 'y/c', 'x/b')
  ];
  Extract('one file', Linked, 'links');
  ShowTree('links');
  // Over itself: the names are of the new file, and one from outside keeps the old
  TFile.CreateHardLink('kept', 'links/x/a');
  TFile.WriteAllText('kept', 'old');
  Extract('again', Linked, 'links');
  ShowTree('links');
  WriteLn('kept: ', TFile.ReadAllText('kept'), ' ', TFile.GetInfo('kept').LinkCount);
  // A file there before is copied: it may be one outside too
  TFile.CreateHardLink('links/before', 'kept');
  Extract('one there before', [EntryOf(AHard, 'new', 'before'), EntryOf(AHard, 'new2', 'new')], 'links');
  ShowTree('links');
  WriteLn('kept: ', TFile.GetInfo('kept').LinkCount);
  // An entry of the name of a link takes the name, and does not write to the file
  Extract('replaced', Linked + [EntryOf(AFile, 'x/b')], 'replaced');
  ShowTree('replaced');
  TTarReader.Create(Archive(Linked)).ExtractAll('copies', [TTarExtractOption.CopyHardLinks]);
  ShowTree('copies');

  // What leads out of the root, or through a link, wherever it points
  Extract('parent', [EntryOf(AFile, 'a/../../evil')], 'p');
  Extract('parent only', [EntryOf(ADir, '..')], 'p');
  Extract('absolute', [EntryOf(AFile, '/evil')], 'p');
  Extract('link out', [EntryOf(ALink, 'l', '..'), EntryOf(AFile, 'l/evil')], 'p');
  Extract('link in', [EntryOf(ADir, 'in'), EntryOf(ALink, 'm', 'in'), EntryOf(ADir, 'm/x')], 'p');
  Extract('link after a directory', [EntryOf(AFile, 'n/a'), EntryOf(ALink, 'n', '..')], 'p');
  Extract('hard link out', [EntryOf(AHard, 'h', '../outside')], 'p');
  Extract(
    'hard link through a link',
    [EntryOf(ALink, 'o', '..'), EntryOf(AHard, 'h', 'o/outside')],
    'p'
  );
  Extract('hard link to nothing', [EntryOf(AHard, 'h', 'nothing')], 'p');
  Extract('hard link to a missing directory', [EntryOf(AHard, 'h', 'no/thing')], 'p');
  Extract('hard link to a directory', [EntryOf(AHard, 'h', 'in')], 'p');
  Extract('hard link to itself', [EntryOf(AFile, 'h'), EntryOf(AHard, 'h', './h')], 'p');
  Extract('a file for a directory', [EntryOf(AFile, 'in')], 'p');
  Extract('below a file', [EntryOf(AFile, 'h/x')], 'p');
  Extract('the root as a file', [EntryOf(AFile, '.')], 'p');
  Extract('fifo', [EntryOf(TTarEntryKind.Fifo, 'fifo')], 'p');
  Extract('device', [EntryOf(TTarEntryKind.BlockDevice, 'sda')], 'p');
  // An installed file system may take `\` for a separator on any target
  Extract('backslash', [EntryOf(AFile, '..\evil')], 'p');
  WriteLn('evil: ', TFile.Exists('evil'), ' ', TFile.Exists('/evil'));
  // Not UTF-8
  var Lossy := EntryOf(AFile, '');
  Lossy.IsLossy := True;
  Lossy.NameBytes := [Ord('x'), $FF];
  Extract('not UTF-8', [Lossy], 'p');
  // Names of other systems are names here
  Extract(
    'names',
    [EntryOf(AFile, 'App::Cpan.3'), EntryOf(AFile, 'aux'), EntryOf(AFile, 'dot.')],
    'q'
  );
  ShowTree('q');

  // A failure leaves the directories finished; nothing is made without entries
  Extract('failure', [EntryOf(ADir, 'r'), EntryOf(AFile, 'r/a'), EntryOf(AFile, '/b')], 'fail');
  ShowTree('fail');
  Extract('empty', [], 'none');
  WriteLn('none: ', TDirectory.Exists('none'));

  // The limit counts the copies of hard links, but not the names
  var R := TTarReader.Create(Archive([EntryOf(AFile, 'f'), EntryOf(AHard, 'g', 'f')]));
  R.MaxTotalSize := 1;
  R.ExtractAll('limit');
  R := TTarReader.Create(Archive([EntryOf(AFile, 'f'), EntryOf(AHard, 'g', 'f')]));
  R.MaxTotalSize := 1;
  try
    R.ExtractAll('limit', [TTarExtractOption.CopyHardLinks]);
  except
    on E: ETarError do
      WriteLn(E.Message);
  end;

  // So does that of the entries count the directories made on the way
  R := TTarReader.Create(Archive([EntryOf(AFile, 'a/b/c')]));
  R.MaxEntryCount := 2;
  try
    R.ExtractAll('limit');
  except
    on E: ETarError do
      WriteLn(E.Message);
  end;

  // Leaves out, renames; Kind and Size stay as they are. The entries before the call are not
  // extracted
  Lossy.Permissions := [TFilePermission.fpOwnerRead];
  R := TTarReader.Create(
    Archive(
      [EntryOf(AFile, 'top/first'), EntryOf(AFile, 'top/skip'), EntryOf(AFile, 'top/keep'), Lossy]
    )
  );
  R.Next;
  R.ExtractAll(
    'filter',
    [],
    function(var Entry: TTarEntry): Boolean
    begin
      if Entry.IsLossy then
      begin
        Entry.Name := 'top/named';
        Entry.IsLossy := False;
      end;
      Entry.Name := Entry.Name.Substring(4);
      Entry.Kind := TTarEntryKind.Directory;
      Entry.Size := 0;
      Result := Entry.Name <> 'skip';
    end
  );
  ShowTree('filter');

  // Files, directories and links themselves, in the order of the names; and one of them alone
  var S := TBytesStream.Create;
  var W := TTarWriter.Create(S);
  W.AddDirectoryContents('all', 'top/');
  W.Add('all/d/');
  W.Add('outside');
  W.Add('all/d/link', 'renamed');
  W.Close;
  S.Position := 0;
  R := TTarReader.Create(S);
  while R.Next do
    WriteLn(
      '  ',
      Ord(R.Entry.Kind),
      ' ',
      R.Entry.Name,
      ' ',
      R.Entry.LinkTarget,
      ' ',
      R.Entry.UserId
    );
  try
    TTarWriter.Create(TBytesStream.Create).AddDirectoryContents('missing');
  except
    on E: Exception do
      WriteLn(E.ClassName, ': ', E.Message);
  end;
  try
    TTarWriter.Create(TBytesStream.Create).Add('missing');
  except
    on E: Exception do
      WriteLn(E.ClassName, ': ', E.Message);
  end;
  TFileSystem.Uninstall;
end.
