// puy-test: no-fs, clock=1795178096000000000, random=12345
program HttpFileHandlerLinks;

// THttpFileHandler and symbolic links, on a file system in memory that adds links to
// TMemoryFileSystem: a link is served only when the real path it leads to is inside the real
// path of the root and no part of it below the root is hidden or a device name (a link out of
// the root, one that only shares the start of the root's name, or one to `.secret` is 404; the
// root itself may be a link, to a hidden name too). In the listing, a link shows as what it
// points to and a broken one is left out.

uses
  System.SysUtils, System.StrUtils, System.Classes, System.IOUtils, Puy.Net.Sockets,
  Puy.Net.Http, Puy.Net.HttpServer, Puy.Testing;

type
  // A connection in memory: reads the bytes given to Create, keeps the bytes written.
  TDuplex = class(TStream)
  private
    FInput: TBytesStream;
    FOutput: TBytesStream;
  public
    constructor Create(const Input: string);
    function Read(var Buffer: TBytes; Offset, Count: Integer): Integer; override;
    function Write(const Buffer: TBytes; Offset, Count: Integer): Integer; override;
    function Seek(const Offset: Int64; Origin: TSeekOrigin): Int64; override;
    function Output: string;
  end;

  // TMemoryFileSystem with symbolic links: Links maps the absolute path of a link to the
  // absolute path it points to. Only what the handler uses follows the links.
  TLinkedFileSystem = class(TRefObject, IFileSystem)
  private
    FInner: TMemoryFileSystem;
    FLinks: TArray<string>;
    FTargets: TArray<string>;
    function Absolute(const Path: string): string;
    function Follow(const Path: string): string;
    function LinkIndex(const Path: string): Integer;
  public
    constructor Create;
    procedure AddLink(const Link, Target: string);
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

constructor TDuplex.Create(const Input: string);
begin
  inherited Create;
  FInput := TBytesStream.Create(TEncoding.UTF8.GetBytes(Input));
  FOutput := TBytesStream.Create;
end;

function TDuplex.Read(var Buffer: TBytes; Offset, Count: Integer): Integer;
begin
  Result := FInput.Read(Buffer, Offset, Count);
end;

function TDuplex.Write(const Buffer: TBytes; Offset, Count: Integer): Integer;
begin
  Result := FOutput.Write(Buffer, Offset, Count);
end;

function TDuplex.Seek(const Offset: Int64; Origin: TSeekOrigin): Int64;
begin
  raise EStreamError.Create('the stream cannot seek');
end;

function TDuplex.Output: string;
begin
  Result := TEncoding.UTF8.GetString(FOutput.Bytes, 0, FOutput.Size);
end;

constructor TLinkedFileSystem.Create;
begin
  inherited Create;
  FInner := TMemoryFileSystem.Create('/work');
end;

procedure TLinkedFileSystem.AddLink(const Link, Target: string);
begin
  SetLength(FLinks, Length(FLinks) + 1);
  FLinks[High(FLinks)] := Link;
  SetLength(FTargets, Length(FTargets) + 1);
  FTargets[High(FTargets)] := Target;
end;

function TLinkedFileSystem.Absolute(const Path: string): string;
begin
  Result := StringReplace(Path, '\', '/', [TReplaceFlag.rfReplaceAll]);
  if not StartsStr('/', Result) then
    Result := '/work/' + Result;
  while EndsStr('/', Result) and (Length(Result) > 1) do
    Result := Copy(Result, 1, Length(Result) - 1);
end;

function TLinkedFileSystem.LinkIndex(const Path: string): Integer;
begin
  for var I := 0 to High(FLinks) do
    if FLinks[I] = Path then
      Exit(I);
  Result := -1;
end;

// The path with every link at its start replaced by its target, until none is left.
function TLinkedFileSystem.Follow(const Path: string): string;
begin
  Result := Absolute(Path);
  var Changed := True;
  while Changed do
  begin
    Changed := False;
    for var I := 0 to High(FLinks) do
      if (Result = FLinks[I]) or StartsStr(FLinks[I] + '/', Result) then
      begin
        Result := FTargets[I] + Copy(Result, Length(FLinks[I]) + 1, Length(Result));
        Changed := True;
      end;
  end;
end;

function TLinkedFileSystem.OpenFile(const Path: string; Mode: TFileOpenMode): IFileHandle;
begin
  Result := FInner.OpenFile(Follow(Path), Mode);
end;

function TLinkedFileSystem.GetInfo(const Path: string; FollowLink: Boolean): TFileSystemInfo;
begin
  if not FollowLink and (LinkIndex(Absolute(Path)) >= 0) then
  begin
    Result := Default(TFileSystemInfo);
    Result.Kind := TFileKind.fkSymLink;
  end
  else
    Result := FInner.GetInfo(Follow(Path), True);
end;

function TLinkedFileSystem.ListDirectory(const Path: string): TArray<TFileSystemEntry>;
begin
  var Directory := Follow(Path);
  Result := FInner.ListDirectory(Directory);
  for var I := 0 to High(FLinks) do
    if ExtractFileDir(FLinks[I]) = Directory then
    begin
      var Entry := Default(TFileSystemEntry);
      Entry.Name := ExtractFileName(FLinks[I]);
      Entry.Kind := TFileKind.fkSymLink;
      SetLength(Result, Length(Result) + 1);
      Result[High(Result)] := Entry;
    end;
end;

procedure TLinkedFileSystem.CreateDirectory(const Path: string; Recursive: Boolean);
begin
  FInner.CreateDirectory(Follow(Path), Recursive);
end;

procedure TLinkedFileSystem.RemoveDirectory(const Path: string);
begin
  FInner.RemoveDirectory(Path);
end;

procedure TLinkedFileSystem.RemoveFile(const Path: string);
begin
  FInner.RemoveFile(Path);
end;

procedure TLinkedFileSystem.Rename(const OldPath, NewPath: string);
begin
  FInner.Rename(OldPath, NewPath);
end;

procedure TLinkedFileSystem.CopyFile(const Source, Dest: string);
begin
  FInner.CopyFile(Source, Dest);
end;

procedure TLinkedFileSystem.SetTime(const Path: string; Kind: TFileTimeKind; const Nanos: Int64);
begin
  FInner.SetTime(Follow(Path), Kind, Nanos);
end;

procedure TLinkedFileSystem.SetReadOnly(const Path: string; ReadOnly: Boolean);
begin
  FInner.SetReadOnly(Path, ReadOnly);
end;

function TLinkedFileSystem.Canonicalize(const Path: string): string;
begin
  Result := FInner.Canonicalize(Follow(Path));
end;

procedure Status(const Handler: THttpHandler; const Target: string);
begin
  var Server := THttpServer.Create(Handler);
  var Connection := TDuplex.Create('GET ' + Target + ' HTTP/1.1'#13#10'Host: h'#13#10 +
    'Connection: close'#13#10#13#10);
  Server.ServeConnection(Connection, TIPEndPoint.Parse('192.0.2.7:50000'));
  var Text := Connection.Output;
  var Body := Copy(Text, Pos(#13#10#13#10, Text) + 4, Length(Text));
  if Length(Body) > 40 then
    Body := '';
  WriteLn(Target, ' -> ', Copy(Text, 1, Pos(#13#10, Text) - 1), ' ', Body);
end;

begin
  var FS := TLinkedFileSystem.Create;
  TFileSystem.Install(FS);
  ForceDirectories('site/docs');
  ForceDirectories('site-private');
  ForceDirectories('secret');
  TFile.WriteAllText('site/hello.txt', 'hello');
  TFile.WriteAllText('site/docs/guide.md', 'guide');
  TFile.WriteAllText('site-private/key.txt', 'private');
  TFile.WriteAllText('secret/password.txt', 'secret');
  FS.AddLink('/work/site/inside.txt', '/work/site/docs/guide.md');
  FS.AddLink('/work/site/manual', '/work/site/docs');
  FS.AddLink('/work/site/up', '/work/site');
  FS.AddLink('/work/site/out.txt', '/work/secret/password.txt');
  FS.AddLink('/work/site/out', '/work/secret');
  FS.AddLink('/work/site/near', '/work/site-private');
  FS.AddLink('/work/site/broken', '/work/missing');
  FS.AddLink('/work/public', '/work/site');
  ForceDirectories('site/.secret');
  ForceDirectories('.hidden-site');
  TFile.WriteAllText('site/.secret/token.txt', 'token');
  TFile.WriteAllText('.hidden-site/page.txt', 'page');
  TFile.WriteAllText('site/docs/nul.txt', 'device');
  FS.AddLink('/work/site/exposed', '/work/site/.secret');
  FS.AddLink('/work/site/exposed.txt', '/work/site/.secret/token.txt');
  FS.AddLink('/work/site/device.txt', '/work/site/docs/nul.txt');
  FS.AddLink('/work/hidden-root', '/work/.hidden-site');

  var Files := THttpFileHandler.Create('site');
  // Links that stay inside the root.
  Status(Files, '/inside.txt');
  Status(Files, '/manual/guide.md');
  Status(Files, '/up/up/hello.txt');
  // Links that lead out of it, also into a directory whose name starts like the root's.
  Status(Files, '/out.txt');
  Status(Files, '/out/password.txt');
  Status(Files, '/out/');
  Status(Files, '/near/key.txt');
  Status(Files, '/broken');
  // Links inside the root to a hidden name or a device name of Windows.
  Status(Files, '/exposed/token.txt');
  Status(Files, '/exposed.txt');
  Status(Files, '/device.txt');

  // The root is a link: the files under its target are served.
  var Public := THttpFileHandler.Create('public');
  Status(Public, '/hello.txt');
  Status(Public, '/inside.txt');
  Status(Public, '/out.txt');
  // The name of the root itself is not checked.
  Status(THttpFileHandler.Create('hidden-root'), '/page.txt');

  // The listing shows a link as what it points to and leaves out a broken one.
  var Opts := THttpFileHandlerOptions.Default;
  Opts.Listing := True;
  var Server := THttpServer.Create(THttpFileHandler.Create('site', Opts));
  var Connection := TDuplex.Create('GET / HTTP/1.1'#13#10'Host: h'#13#10'Connection: close'#13#10#13#10);
  Server.ServeConnection(Connection, TIPEndPoint.Parse('192.0.2.7:50000'));
  var Text := Connection.Output;
  for var Line in SplitString(Copy(Text, Pos(#13#10#13#10, Text) + 4, Length(Text)), #10) do
    if StartsStr('<li>', Line) then
      WriteLn(Line);
  TFileSystem.Uninstall;
end.
