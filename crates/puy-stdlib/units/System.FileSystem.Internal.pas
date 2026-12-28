// Does the operations on files that extensions ask for (docs/spec/extensions.md 5.11): each is a
// task that calls Perform with the number of the operation. The units of extensions that use files
// use this one, which gives them nothing: its initialization registers Perform.
unit System.FileSystem.Internal;

interface

implementation

uses
  System.FileSystem.Internal.Native,
  System.SysUtils;

const
  // The bytes ReadAll asks for at a time: what is left by the size of the file, within these (a
  // file may have more than its size says).
  LeastPart = 65536;
  MostPart = 1048576;

type
  // A file an extension opened, which holds a reference to this.
  TExtensionFile = class(TRefObject)
  private
    FFile: IFileHandle;
  public
    constructor Create(const AFile: IFileHandle);
    destructor Destroy; override;
    // The file (EInvalidOperation once it is closed).
    function Opened: IFileHandle;
    procedure Close;
  end;

constructor TExtensionFile.Create(const AFile: IFileHandle);
begin
  inherited Create;
  FFile := AFile;
end;

destructor TExtensionFile.Destroy;
begin
  try
    Close;
  except
    // The extension let go of the file without asking how closing it went
    on EInOutError do
    begin
    end;
    on ENotSupportedException do
    begin
    end;
  end;
  inherited Destroy;
end;

function TExtensionFile.Opened: IFileHandle;
begin
  if FFile = nil then
    raise EInvalidOperation.Create('the file is closed');
  Result := FFile;
end;

procedure TExtensionFile.Close;
begin
  if FFile = nil then
    Exit;
  var F := FFile;
  FFile := nil;
  try
    F.Flush;
  finally
    F.Close;
  end;
end;

function OpenFile(const FS: IFileSystem; const Path: string; Mode: TFileOpenMode): IFileHandle;
begin
  Result := FS.OpenFile(Path, Mode);
  if Result = nil then
    raise EInOutError.Create('cannot open file ''' + Path + ''': the file system gave no file');
end;

function ReadPart(const F: IFileHandle; Count: Integer): TArray<Byte>;
begin
  Result := F.Read(Count);
  if Length(Result) > Count then
    raise EInOutError.Create(
      'the file system gave ' + IntToStr(Length(Result)) + ' bytes for ' + IntToStr(Count)
    );
end;

// N, which a file system gave as What: a size or a position.
function Checked(const N: Int64; const What: string): Int64;
begin
  if N < 0 then
    raise EInOutError.Create('the file system gave the ' + What + ' ' + IntToStr(N));
  Result := N;
end;

function SizeOfFile(const F: IFileHandle): Int64;
begin
  Result := Checked(F.GetSize, 'size');
end;

function SeekTo(const F: IFileHandle; const Offset: Int64; Origin: TFileSeekOrigin): Int64;
begin
  // The file system is not asked for a position before the start
  var From: Int64 := 0;
  case Origin of
    TFileSeekOrigin.fsoCurrent: From := Checked(F.Seek(0, TFileSeekOrigin.fsoCurrent), 'position');
    TFileSeekOrigin.fsoEnd: From := SizeOfFile(F);
  end;
  if Offset < -From then
    raise EArgumentException.Create(
      'cannot seek to ' + IntToStr(Offset) + ' from ' + IntToStr(From) +
          ': before the start of the file'
    );
  Result := Checked(F.Seek(Offset, Origin), 'position');
end;

procedure ReadAll(Id: Int64; const F: IFileHandle);
begin
  var Left := SizeOfFile(F);
  while True do
  begin
    var Count := MostPart;
    if Left < LeastPart then
      Count := LeastPart
    else if Left < MostPart then
      Count := Integer(Left);
    var Part := ReadPart(F, Count);
    if Length(Part) = 0 then
      Exit;
    GiveBytes(Id, Part);
    Dec(Left, Length(Part));
  end;
end;

procedure GiveInfoOf(Id: Int64; const Info: TFileSystemInfo);
begin
  GiveInfo(
    Id,
    Ord(Info.Kind),
    Checked(Info.Size, 'size'),
    Info.ReadOnly,
    Info.HasModified,
    Info.Modified,
    Info.HasAccessed,
    Info.Accessed,
    Info.HasCreated,
    Info.Created
  );
end;

procedure GiveEntriesOf(Id: Int64; const Entries: TArray<TFileSystemEntry>);
begin
  var Names: TArray<string>;
  var Kinds: TArray<Integer>;
  SetLength(Names, Length(Entries));
  SetLength(Kinds, Length(Entries));
  for var I := 0 to High(Entries) do
  begin
    Names[I] := Entries[I].Name;
    Kinds[I] := Ord(Entries[I].Kind);
  end;
  GiveEntries(Id, Names, Kinds);
end;

// The operations on an open file (the numbers of `FileOp`, `puy-ext`).
procedure PerformOnFile(Id: Int64; const R: TRequest);
begin
  var Held := FileOf(Id) as TExtensionFile;
  if R.Op = 8 then
  begin
    Held.Close;
    Exit;
  end;
  var F := Held.Opened;
  case R.Op of
    2:
      if R.Number = 0 then
        GiveBytes(Id, nil)
      else
        GiveBytes(Id, ReadPart(F, Integer(R.Number)));
    3:
      if Length(R.Bytes) > 0 then
        F.Write(R.Bytes, 0, Length(R.Bytes));
    4: GiveInt(Id, SeekTo(F, R.Number, TFileSeekOrigin(R.Second)));
    5: GiveInt(Id, SizeOfFile(F));
    6: F.SetSize(R.Number);
    7: F.Flush;
  end;
end;

// The operations on a path.
procedure PerformOnPath(Id: Int64; const R: TRequest);
begin
  var FS := TFileSystem.Installed;
  if FS = nil then
    FS := TFileSystem.Host;
  case R.Op of
    1: GiveFile(Id, TExtensionFile.Create(OpenFile(FS, R.Path, TFileOpenMode(R.Number))));
    9:
    begin
      var F := OpenFile(FS, R.Path, TFileOpenMode.omRead);
      try
        GiveBytes(Id, nil);
        ReadAll(Id, F);
      finally
        F.Close;
      end;
    end;
    10:
    begin
      var F := OpenFile(FS, R.Path, TFileOpenMode.omCreate);
      try
        if Length(R.Bytes) > 0 then
          F.Write(R.Bytes, 0, Length(R.Bytes));
        // Not after a failure, which its own would hide
        F.Flush;
      finally
        F.Close;
      end;
    end;
    11: GiveInfoOf(Id, FS.GetInfo(R.Path, R.Number <> 0));
    12: GiveEntriesOf(Id, FS.ListDirectory(R.Path));
    13: FS.CreateDirectory(R.Path, R.Number <> 0);
    14: FS.RemoveDirectory(R.Path);
    15: FS.RemoveFile(R.Path);
    16: FS.Rename(R.Path, R.Dest);
    17: FS.CopyFile(R.Path, R.Dest);
    18: FS.SetTime(R.Path, TFileTimeKind(R.Number), R.Second);
    19: FS.SetReadOnly(R.Path, R.Number <> 0);
    20: GiveText(Id, FS.Canonicalize(R.Path));
  end;
end;

procedure Perform(Id: Int64);
begin
  var R := TakeRequest(Id);
  try
    if R.Op in [2..8] then
      PerformOnFile(Id, R)
    else
      PerformOnPath(Id, R);
  except
    // The failures of a file system, which the extension can tell apart. The task ends with any
    // other exception, which is then the extension's.
    on E: EInOutError do
      GiveError(Id, False, E.Message, E.ErrorCode, Ord(E.ErrorKind));
    on E: ENotSupportedException do
      GiveError(Id, True, E.Message, 0, Ord(E.ErrorKind));
  end;
end;

initialization
  Serve(Perform);

finalization
  Serve(nil);
end.
