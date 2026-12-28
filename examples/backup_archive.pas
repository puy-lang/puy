program BackupArchive;

// Back up a folder to a .tar.gz, list the archive, and restore a part of it. The archive is
// read and written as a stream: no file is held in memory as a whole.
uses
  Puy.Tar,
  Puy.Testing,
  System.Classes,
  System.IOUtils,
  System.SysUtils,
  System.ZLib;

procedure WriteSite;
begin
  TDirectory.CreateDirectory('site/logs');
  TFile.WriteAllText('site/index.html', '<h1>Hello</h1>');
  TFile.WriteAllText('site/deploy.sh', 'echo deployed');
  TFile.SetPermissions(
    'site/deploy.sh',
    TFile.GetPermissions('site/deploy.sh') + [TFilePermission.fpOwnerExecute]
  );
  TFile.WriteAllText('site/logs/today.log', 'GET /');
  TFile.CreateSymLink('site/home.html', 'index.html');
end;

procedure Backup(const Folder, FileName: string);
begin
  var Target := TFile.Create(FileName);
  try
    // 31 is the gzip format
    var Gzip := TZCompressionStream.Create(Target, TZCompressionLevel.zcDefault, 31);
    var Archive := TTarWriter.Create(Gzip);
    Archive.AddDirectoryContents(Folder, 'backup');
    // Each writes its end into the next: the archive, then gzip
    Archive.Close;
    Gzip.Close;
  finally
    Target.Close;
  end;
end;

procedure List(const FileName: string);
begin
  var Source := TFile.OpenRead(FileName);
  try
    var Archive := TTarReader.Create(TZDecompressionStream.Create(Source, 31));
    while Archive.Next do
      case Archive.Entry.Kind of
        TTarEntryKind.Directory: WriteLn(Archive.Entry.Name, '/');
        TTarEntryKind.SymLink:
          WriteLn(Archive.Entry.Name, ' -> ', Archive.Entry.LinkTarget);
      else
        WriteLn(Archive.Entry.Name, ' (', Archive.Entry.Size, ' bytes)');
      end;
  finally
    Source.Close;
  end;
end;

// Restore everything but the logs, without the folder the names start with.
procedure Restore(const FileName, Folder: string);
begin
  var Source := TFile.OpenRead(FileName);
  try
    var Archive := TTarReader.Create(TZDecompressionStream.Create(Source, 31));
    Archive.MaxTotalSize := 1024 * 1024;
    Archive.ExtractAll(
      Folder,
      [],
      function(var Entry: TTarEntry): Boolean
      begin
        Entry.Name := Entry.Name.Substring(Length('backup/'));
        Result := (Entry.Name <> 'logs') and not Entry.Name.StartsWith('logs/');
      end
    );
  finally
    Source.Close;
  end;
end;

begin
  // Files in memory, which keep permissions and links on every system
  TFileSystem.Install(TMemoryFileSystem.Create);
  try
    WriteSite;
    Backup('site', 'site.tar.gz');
    List('site.tar.gz');
    Restore('site.tar.gz', 'restored');
    WriteLn('Restored:');
    for var Name in TDirectory.GetFileSystemEntries('restored') do
      WriteLn('  ', TPath.GetFileName(Name), ': ', TFile.ReadAllText(Name));
    WriteLn(
      'Still executable: ',
      TFilePermission.fpOwnerExecute in TFile.GetPermissions('restored/deploy.sh')
    );
  finally
    TFileSystem.Uninstall;
  end;
end.
