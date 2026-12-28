// puy-test: native-only, no-fs, clock=0
program SqliteVfsCreate;

// SQLite on an installed file system (the VFS puy-fs; docs/spec/stdlib/Puy.Data.Sqlite/README.md
// 1.1) creates a missing database without cutting one that another program creates in the
// meantime. A file system that does not know omOpenOrCreate says so, and still reads a database
// that exists (to write it, SQLite creates a journal, unless the journal is kept in
// memory).

uses
  System.SysUtils, System.IOUtils, Puy.Data, Puy.Data.Sqlite, Puy.Testing;

type
  // Passes everything on to a file system in memory. When Rival is set, "another program" puts a
  // copy of the database seed.db at the path a program has just found missing. With Old, only
  // the first four modes.
  TRivalFs = class(TRefObject, IFileSystem)
  private
    FInner: IFileSystem;
  public
    Rival: Boolean;
    Old: Boolean;
    constructor Create;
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

constructor TRivalFs.Create;
begin
  inherited Create;
  FInner := TMemoryFileSystem.Create;
end;

function TRivalFs.OpenFile(const Path: string; Mode: TFileOpenMode): IFileHandle;
begin
  WriteLn('  (open ', Path, ' ', Mode, ')');
  if Old and (Mode > TFileOpenMode.omCreate) then
    raise ENotSupportedException.Create('this file system cannot create a file that way');
  try
    Result := FInner.OpenFile(Path, Mode);
  except
    on E: EInOutError do
    begin
      if Rival then
      begin
        Rival := False;
        FInner.CopyFile('seed.db', Path);
      end;
      raise;
    end;
  end;
end;

function TRivalFs.GetInfo(const Path: string; FollowLink: Boolean): TFileSystemInfo;
begin
  Result := FInner.GetInfo(Path, FollowLink);
end;

function TRivalFs.ListDirectory(const Path: string): TArray<TFileSystemEntry>;
begin
  Result := FInner.ListDirectory(Path);
end;

procedure TRivalFs.CreateDirectory(const Path: string; Recursive: Boolean);
begin
  FInner.CreateDirectory(Path, Recursive);
end;

procedure TRivalFs.RemoveDirectory(const Path: string);
begin
  FInner.RemoveDirectory(Path);
end;

procedure TRivalFs.RemoveFile(const Path: string);
begin
  FInner.RemoveFile(Path);
end;

procedure TRivalFs.Rename(const OldPath, NewPath: string);
begin
  FInner.Rename(OldPath, NewPath);
end;

procedure TRivalFs.CopyFile(const Source, Dest: string);
begin
  FInner.CopyFile(Source, Dest);
end;

procedure TRivalFs.SetTime(const Path: string; Kind: TFileTimeKind; const Nanos: Int64);
begin
  FInner.SetTime(Path, Kind, Nanos);
end;

procedure TRivalFs.SetReadOnly(const Path: string; ReadOnly: Boolean);
begin
  FInner.SetReadOnly(Path, ReadOnly);
end;

function TRivalFs.Canonicalize(const Path: string): string;
begin
  Result := FInner.Canonicalize(Path);
end;

procedure Show(const What, Path: string);
begin
  WriteLn(What);
  var Db := TDatabase.Open(TSqliteDriver.Create, Path);
  try
    var Rows := Db.Query('select count(*), min(name) from sqlite_master');
    Rows.Next;
    if Rows.GetInt64(0) = 0 then
      WriteLn('  an empty database')
    else
      WriteLn('  the table ', Rows.GetString(1));
    Rows.Close;
  except
    on E: Exception do
      WriteLn('  ', E.ClassName, ': ', E.Message);
  end;
  Db.Close;
end;

begin
  var Fs := TRivalFs.Create;
  TFileSystem.Install(Fs);
  WriteLn('create');
  var Db := TDatabase.Open(TSqliteDriver.Create, 'seed.db');
  Db.Exec('create table kept(x integer)');
  Db.Close;

  Show('missing', 'new.db');
  Fs.Rival := True;
  Show('created by another program in the meantime', 'x.db');

  Fs.Old := True;
  Show('missing, on a file system that does not know the mode', 'old.db');
  WriteLn('  created: ', TFile.Exists('old.db'));
  Show('existing, on a file system that does not know the mode', 'seed.db');
  Db := TDatabase.Open(TSqliteDriver.Create, 'seed.db');
  try
    Db.Exec('create table more(x integer)');
  except
    on E: ENotSupportedException do
      WriteLn('  ', E.ClassName, ': ', E.Message);
  end;
  Db.Close;
  var Options := TSqliteOptions.Default;
  Options.JournalMode := TSqliteJournalMode.jmMemory;
  Db := TDatabase.Open(TSqliteDriver.Create(Options), 'seed.db');
  Db.Exec('insert into kept values (1)');
  WriteLn('  written with the journal in memory');
  Db.Close;
end.
