// puy-test: no-fs, clock=1781000000000000000
program TarExtractLetters;

// Hard links extracted where names differ only in their letters are one name and files have no
// identity, as on Windows (spec/stdlib/Puy.Tar/README.md 5.2): the file is never lost, whether it
// is linked, copied because links do not work, or refused by the limit.
uses
  Puy.Tar,
  Puy.Testing,
  System.Classes,
  System.IOUtils,
  System.SysUtils;

type
  TLettersFs = class(TRefObject, IFileSystem, IFileSystemLinks)
  private
    FInner: TMemoryFileSystem;
  public
    // Has no hard links, like a disk of the OS that has none
    IsWithoutLinks: Boolean;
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

constructor TLettersFs.Create(const Inner: TMemoryFileSystem);
begin
  inherited Create;
  FInner := Inner;
end;

function TLettersFs.OpenFile(const Path: string; Mode: TFileOpenMode): IFileHandle;
begin
  Result := FInner.OpenFile(LowerCase(Path), Mode);
end;

function TLettersFs.GetInfo(const Path: string; FollowLink: Boolean): TFileSystemInfo;
begin
  Result := FInner.GetInfo(LowerCase(Path), FollowLink);
  Result.HasIdentity := False;
end;

function TLettersFs.ListDirectory(const Path: string): TArray<TFileSystemEntry>;
begin
  Result := FInner.ListDirectory(LowerCase(Path));
end;

procedure TLettersFs.CreateDirectory(const Path: string; Recursive: Boolean);
begin
  FInner.CreateDirectory(LowerCase(Path), Recursive);
end;

procedure TLettersFs.RemoveDirectory(const Path: string);
begin
  FInner.RemoveDirectory(LowerCase(Path));
end;

procedure TLettersFs.RemoveFile(const Path: string);
begin
  FInner.RemoveFile(LowerCase(Path));
end;

procedure TLettersFs.Rename(const OldPath, NewPath: string);
begin
  FInner.Rename(LowerCase(OldPath), LowerCase(NewPath));
end;

procedure TLettersFs.CopyFile(const Source, Dest: string);
begin
  FInner.CopyFile(LowerCase(Source), LowerCase(Dest));
end;

procedure TLettersFs.SetTime(const Path: string; Kind: TFileTimeKind; const Nanos: Int64);
begin
  FInner.SetTime(LowerCase(Path), Kind, Nanos);
end;

procedure TLettersFs.SetReadOnly(const Path: string; ReadOnly: Boolean);
begin
  FInner.SetReadOnly(LowerCase(Path), ReadOnly);
end;

function TLettersFs.Canonicalize(const Path: string): string;
begin
  Result := FInner.Canonicalize(LowerCase(Path));
end;

procedure TLettersFs.CreateSymLink(const Path, Target: string);
begin
  FInner.CreateSymLink(LowerCase(Path), Target);
end;

function TLettersFs.ReadLink(const Path: string): string;
begin
  Result := FInner.ReadLink(LowerCase(Path));
end;

procedure TLettersFs.CreateHardLink(const Path, Target: string);
begin
  if IsWithoutLinks then
  begin
    var Failure := EInOutError.Create('no hard links here');
    Failure.ErrorKind := TIOErrorKind.ekPermissionDenied;
    raise Failure;
  end;
  FInner.CreateHardLink(LowerCase(Path), LowerCase(Target));
end;


procedure Add(Writer: TTarWriter; const Name: string; const LinkTarget: string = '');
begin
  var E := Default(TTarEntry);
  E.Name := Name;
  E.Size := 4;
  if LinkTarget <> '' then
  begin
    E.Kind := TTarEntryKind.HardLink;
    E.LinkTarget := LinkTarget;
  end;
  Writer.AddEntry(E, TStringStream.Create('text'));
end;

procedure Extract(const Path: string; const MaxTotalSize: Int64 = 0);
begin
  var S := TBytesStream.Create;
  var W := TTarWriter.Create(S);
  Add(W, 'dir/a');
  Add(W, 'b', 'dir/a');
  Add(W, 'dir/A', 'dir/a');
  W.Close;
  S.Position := 0;
  var R := TTarReader.Create(S);
  R.MaxTotalSize := MaxTotalSize;
  try
    R.ExtractAll(Path);
  except
    on E: ETarError do
      WriteLn(E.Message);
  end;
end;

procedure Show(const Path: string);
begin
  for var Name in TDirectory.GetFiles(Path, '*', TSearchOption.soAllDirectories) do
    Write(Name.Replace('\', '/'), '=', TFile.ReadAllText(Name), ' ');
  WriteLn;
end;

begin
  var FS := TLettersFs.Create(TMemoryFileSystem.Create('/work'));
  TFileSystem.Install(FS);
  // The second time over the first
  for var Pass := 1 to 2 do
  begin
    Extract('out');
    Show('out');
    TFile.WriteAllText('out/b', 'new');
    Show('out');
  end;
  // The name to hold the link is taken: copied, and what has it stays
  TFile.WriteAllText('out/b.puy-link', 'mine');
  Extract('out');
  TFile.WriteAllText('out/b', 'new');
  Show('out');

  WriteLn('without links');
  FS.IsWithoutLinks := True;
  Extract('copied');
  TFile.WriteAllText('copied/b', 'new');
  Show('copied');
  // The limit leaves what is there: 4 for the file, 4 for b
  Extract('copied', 8);
  Show('copied');
  Extract('copied', 4);
  Show('copied');
end.
