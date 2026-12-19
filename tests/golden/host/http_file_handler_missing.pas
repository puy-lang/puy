// puy-test: clock=1795178096000000000, random=12345
program HttpFileHandlerMissing;

// THttpFileHandlerOptions.ServeIndexForMissing and OnMissing: a path that cannot be resolved,
// whose last part has no `.`, gets the index file of the root (with its headers, conditional
// requests and ranges); OnMissing answers a missing path and a directory without an index
// first, or passes with nil; refused paths and a missing root never reach either.

uses
  System.SysUtils, System.Classes, System.IOUtils, Puy.Net.Sockets, Puy.Net.Http,
  Puy.Net.HttpServer, Puy.Testing;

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

// Writes the status line, the fields that tell about the answer, and the body; returns the
// entity tag.
function Show(
  const Handler: THttpHandler;
  const Target: string;
  const Fields: string = '';
  const Method: string = 'GET'
): string;
begin
  Result := '';
  var Server := THttpServer.Create(Handler);
  var Connection := TDuplex.Create(Method + ' ' + Target + ' HTTP/1.1'#13#10'Host: h'#13#10 +
    Fields + 'Connection: close'#13#10#13#10);
  Server.ServeConnection(Connection, TIPEndPoint.Parse('192.0.2.7:50000'));
  var Text := Connection.Output;
  var Lines := Text.Split([#13#10]);
  Write(Method, ' ', Target, ' -> ', Lines[0]);
  for var Line in Lines do
    if Line.StartsWith('ETag: ') or Line.StartsWith('Content-Type: ') or
      Line.StartsWith('Content-Range: ') or Line.StartsWith('Cache-Control: ') then
    begin
      Write(' | ', Line);
      if Line.StartsWith('ETag: ') then
        Result := Copy(Line, 7, Length(Line));
    end;
  WriteLn(' | "', Copy(Text, Pos(#13#10#13#10, Text) + 4, Length(Text)), '"');
end;

// Answers each request it is given with what it was given: a listing of the directory for
// mkNoIndex, nil for a path under `pass`, an exception for `fail`, a text otherwise.
function Hook(const Missing: THttpFileMissing): THttpServerResponse;
const
  Kinds: array[THttpFileMissingKind] of string = ('mkNotFound', 'mkNoIndex');
begin
  WriteLn('  OnMissing: ', Kinds[Missing.Kind], ' "', Missing.Path, '" root ', Missing.Root,
    ' ', Missing.Request.Method, ' ', Missing.Request.Path);
  if Missing.Path.StartsWith('pass') then
    Exit(nil);
  if Missing.Path = 'fail' then
    raise Exception.Create('the hook failed');
  if Missing.Kind = THttpFileMissingKind.mkNoIndex then
  begin
    var Names := '';
    for var Entry in Missing.FileSystem.ListDirectory(
      IncludeTrailingPathDelimiter(Missing.Root) + Missing.Path.Replace('/', PathDelim)
    ) do
      Names := Names + Entry.Name + ' ';
    Exit(THttpServerResponse.Text('listing: ' + Names.Trim));
  end;
  Result := THttpServerResponse.Text('hook: ' + Missing.Path, THttpStatus.NotFound);
end;

begin
  var Memory: IFileSystem := TMemoryFileSystem.Create;
  TFileSystem.Install(Memory);
  TDirectory.CreateDirectory('site/docs');
  TDirectory.CreateDirectory('site/.git');
  TFile.WriteAllText('site/index.html', '<p>app</p>');
  TFile.WriteAllText('site/app.js', 'run();');
  TFile.WriteAllText('site/docs/a.txt', 'a');
  TFile.WriteAllText('site/docs/b.txt', 'b');
  TFile.WriteAllText('site/.git/config', 'secret');
  TDirectory.CreateDirectory('bare');
  TFile.WriteAllText('bare/app.js', 'run();');
  TFileSystem.Uninstall;

  var Defaults := THttpFileHandlerOptions.Default;
  WriteLn('Default: ServeIndexForMissing ', Defaults.ServeIndexForMissing, ', OnMissing ',
    Assigned(Defaults.OnMissing));

  WriteLn('-- ServeIndexForMissing');
  var Options := THttpFileHandlerOptions.Default;
  Options.ServeIndexForMissing := True;
  Options.CacheControl := 'no-cache';
  var Files := THttpFileHandler.Create(Memory, 'site', Options);
  var Tag := Show(Files, '/users/42');
  Show(Files, '/users/42/');
  Show(Files, '/users', '', 'HEAD');
  Show(Files, '/users/42', 'If-None-Match: ' + Tag + #13#10);
  Show(Files, '/users/42', 'Range: bytes=3-5'#13#10);
  Show(Files, '/app.js');
  Show(Files, '/app.js/next');
  Show(Files, '/missing.js');
  Show(Files, '/users/v1.2');
  Show(Files, '/docs/');
  Show(Files, '/.git/config');
  Show(Files, '/.missing');
  Show(Files, '/con');
  Show(Files, '/users', '', 'POST');
  // A root without an index file, and a root that does not exist
  Show(THttpFileHandler.Create(Memory, 'bare', Options), '/users');
  Show(THttpFileHandler.Create(Memory, 'nowhere', Options), '/users');

  WriteLn('-- OnMissing');
  Options := THttpFileHandlerOptions.Default;
  Options.ServeIndexForMissing := True;
  Options.OnMissing := Hook;
  Files := THttpFileHandler.Create(Memory, 'site', Options);
  Show(Files, '/nope/deeper');
  Show(Files, '/nope.js', '', 'HEAD');
  Show(Files, '/docs/');
  Show(Files, '/');
  Show(Files, '/pass/through');
  Show(Files, '/pass/through.css');
  Show(Files, '/fail');
  Show(Files, '/.git/config');
  Show(Files, '/app.js');
  Show(THttpFileHandler.Create(Memory, 'nowhere', Options), '/users');
  // Without ServeIndexForMissing, nil from the hook is 404
  Options.ServeIndexForMissing := False;
  Show(THttpFileHandler.Create(Memory, 'site', Options), '/pass/through');
  // A root without an index file: the root itself is a directory without an index
  Show(THttpFileHandler.Create(Memory, 'bare', Options), '/');

  WriteLn('-- Create');
  Options := THttpFileHandlerOptions.Default;
  Options.ServeIndexForMissing := True;
  Options.IndexFile := '';
  try
    THttpFileHandler.Create(Memory, 'site', Options);
  except
    on E: EArgumentException do
      WriteLn(E.ClassName, ': ', E.Message);
  end;
  try
    THttpFileHandler.Create('site', Options);
  except
    on E: EArgumentException do
      WriteLn(E.ClassName, ': ', E.Message);
  end;
end.
