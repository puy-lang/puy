// puy-test: test-fs, clock=100
program FileCreateNew;

// TFile.Open with fmCreateNew creates the file in one step with refusing one that exists, and
// fmOpenOrCreate, OpenWrite and AppendAllText never cut a file that another program creates
// while they run; neither do TStreamWriter and TBinaryWriter that append. The same holds for the
// host's file system, for TMemoryFileSystem and for an installed file system that knows the
// modes; one that does not know them says so.

uses
  System.SysUtils, System.Classes, System.IOUtils, Puy.Testing;

type
  // Passes everything on to another file system. When Rival is set, "another program" creates
  // the file at the moment a program finds it missing. With Old, only the first four modes.
  TRivalFs = class(TRefObject, IFileSystem)
  private
    FInner: IFileSystem;
  public
    Rival: Boolean;
    Old: Boolean;
    constructor Create(const Inner: IFileSystem);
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
    procedure CreateRival(const Path: string);
  end;

constructor TRivalFs.Create(const Inner: IFileSystem);
begin
  inherited Create;
  FInner := Inner;
end;

procedure TRivalFs.CreateRival(const Path: string);
begin
  if not Rival then
    Exit;
  Rival := False;
  var H := FInner.OpenFile(Path, TFileOpenMode.omCreate);
  H.Write([Ord('r'), Ord('i'), Ord('v'), Ord('a'), Ord('l')], 0, 5);
  H.Close;
end;

function TRivalFs.OpenFile(const Path: string; Mode: TFileOpenMode): IFileHandle;
begin
  WriteLn('  (open ', Path, ' ', Mode, ')');
  if Old and (Mode > TFileOpenMode.omCreate) then
    raise ENotSupportedException.Create('this file system cannot create a file that way');
  // Another program is faster than one that creates the file only if it is missing
  if Mode = TFileOpenMode.omCreateNew then
    CreateRival(Path);
  try
    Result := FInner.OpenFile(Path, Mode);
  except
    on E: EInOutError do
    begin
      CreateRival(Path);
      raise;
    end;
  end;
end;

function TRivalFs.GetInfo(const Path: string; FollowLink: Boolean): TFileSystemInfo;
begin
  try
    Result := FInner.GetInfo(Path, FollowLink);
  except
    on E: EInOutError do
    begin
      CreateRival(Path);
      raise;
    end;
  end;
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

// Opens Path in one of the ways and writes `me`, then shows what is in the file.
procedure Attempt(const What, Path: string; Op: Integer);
begin
  try
    var S: TFileStream;
    case Op of
      0: S := TFile.Open(Path, TFileMode.fmCreateNew);
      1: S := TFile.Open(Path, TFileMode.fmOpenOrCreate);
      2: S := TFile.OpenWrite(Path);
      3: S := TFile.Open(Path, TFileMode.fmAppend);
      4: S := TFileStream.Create(Path, fmCreate or fmExclusive);
    else
      S := TFile.Open(Path, TFileMode.fmOpenOrCreate, TFileAccess.faRead);
    end;
    WriteLn(What, ': opened, size ', S.Size, ' at ', S.Position);
    if Op <> 5 then
      S.WriteBuffer([Ord('m'), Ord('e')], 2);
    S.Close;
  except
    on E: EInOutError do
      WriteLn(What, ': ', E.ClassName, ' ', E.ErrorKind, ': ', E.Message);
    on E: EStreamError do
      WriteLn(What, ': ', E.ClassName, ' ', E.ErrorKind, ': ', E.Message);
    on E: ENotSupportedException do
      WriteLn(What, ': ', E.ClassName, ': ', E.Message);
  end;
  if TFile.Exists(Path) then
  begin
    var Contents := TFile.ReadAllText(Path);
    WriteLn('  contents: ', Contents);
  end;
end;

const
  Writers: array[Boolean] of string = ('stream writer', 'binary writer');

// Appends `me` to Path with a TStreamWriter or a TBinaryWriter, then shows what is in the file.
procedure AttemptWriter(const What, Path: string; Binary: Boolean);
begin
  try
    if Binary then
    begin
      var W := TBinaryWriter.Create(Path, True);
      W.Write([Byte(Ord('m')), Byte(Ord('e'))]);
      W.Close;
    end
    else
    begin
      var W := TStreamWriter.Create(Path, True);
      W.Write('me');
      W.Close;
    end;
    WriteLn(What, ': written');
  except
    on E: EStreamError do
      WriteLn(What, ': ', E.ClassName, ' ', E.ErrorKind, ': ', E.Message);
    on E: ENotSupportedException do
      WriteLn(What, ': ', E.ClassName, ': ', E.Message);
  end;
  if TFile.Exists(Path) then
    WriteLn('  contents: ', TFile.ReadAllText(Path));
end;

// The ways of creating a file, on the file system in use.
procedure Modes;
begin
  TDirectory.CreateDirectory('dir');
  Attempt('create new', 'a', 0);
  Attempt('create new again', 'a', 0);
  Attempt('create new over a directory', 'dir', 0);
  Attempt('create new without the directory', 'none/a', 0);
  Attempt('exclusive stream', 'b', 4);
  Attempt('exclusive stream again', 'b', 4);
  Attempt('open or create', 'c', 1);
  Attempt('open or create to read', 'c', 5);
  Attempt('open or create without the directory', 'none/c', 1);
  Attempt('open or create over a directory', 'dir', 1);
  Attempt('append to a directory', 'dir', 3);
  Attempt('open write', 'd', 2);
  Attempt('append', 'e', 3);
  Attempt('append again', 'e', 3);
  TFile.SetAttributes('c', [TFileAttribute.faReadOnly]);
  Attempt('read-only to read', 'c', 5);
  Attempt('read-only to write', 'c', 1);
  for var Binary := False to True do
  begin
    var Name := Writers[Binary];
    var Path := Name[1] + '.txt';
    AttemptWriter(Name, Path, Binary);
    AttemptWriter(Name + ' again', Path, Binary);
    AttemptWriter(Name + ' without the directory', 'none/' + Path, Binary);
    AttemptWriter(Name + ' on a directory', 'dir', Binary);
    AttemptWriter(Name + ' on a read-only file', 'c', Binary);
  end;
end;

begin
  WriteLn('host');
  Modes;
  WriteLn('memory');
  TFileSystem.Install(TMemoryFileSystem.Create);
  Modes;

  WriteLn('another program creates the file in the meantime');
  var Names: TArray<string> := ['create new', 'open or create', 'open write', 'append'];
  for var Op := 0 to High(Names) do
  begin
    var Fs := TRivalFs.Create(TMemoryFileSystem.Create);
    Fs.Rival := True;
    TFileSystem.Install(Fs);
    Attempt(Names[Op], 'x', Op);
  end;
  for var Binary := False to True do
  begin
    var Fs := TRivalFs.Create(TMemoryFileSystem.Create);
    Fs.Rival := True;
    TFileSystem.Install(Fs);
    AttemptWriter(Writers[Binary], 'x', Binary);
  end;

  WriteLn('a file system that does not know the modes');
  var OldFs := TRivalFs.Create(TMemoryFileSystem.Create);
  OldFs.Old := True;
  TFileSystem.Install(OldFs);
  for var Op := 0 to High(Names) do
    Attempt(Names[Op], 'x', Op);
  AttemptWriter('stream writer', 'x', False);
  AttemptWriter('binary writer', 'x', True);
  TFile.WriteAllText('x', '');
  Attempt('open write of an existing file', 'x', 2);
  AttemptWriter('stream writer of an existing file', 'x', False);
  AttemptWriter('binary writer of an existing file', 'x', True);
end.
