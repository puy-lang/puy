// puy-test: test-fs, clock=1795178096000000000, random=12345
program HttpFileHandler;

// THttpFileHandler on a connection in memory over the runner's file system: files and their
// media types, the methods, directories (the redirect, the index file, the listing), the parts
// of a path that are refused (`..`, hidden names, `\`, `:`, NUL, device names of Windows), a
// root that does not exist, and the checks of the options.

uses
  System.SysUtils, System.Classes, System.IOUtils, Puy.Net.Sockets, Puy.Net.Http,
  Puy.Net.HttpServer;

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

// Sends one request for Target with Method and prints the answer, a line per line.
procedure Get(const Handler: THttpHandler; const Target: string; const Method: string = 'GET');
begin
  var Server := THttpServer.Create(Handler);
  var Connection := TDuplex.Create(Method + ' ' + Target + ' HTTP/1.1'#13#10'Host: h'#13#10 +
    'Connection: close'#13#10#13#10);
  Server.ServeConnection(Connection, TIPEndPoint.Parse('192.0.2.7:50000'));
  WriteLn('> ', Method, ' ', Target);
  WriteLn(StringReplace(Connection.Output, #13#10, '|'#10, [TReplaceFlag.rfReplaceAll]));
  WriteLn('--');
end;

// Only the status line of the answer.
procedure Status(const Handler: THttpHandler; const Target: string);
begin
  var Server := THttpServer.Create(Handler);
  var Connection := TDuplex.Create('GET ' + Target + ' HTTP/1.1'#13#10'Host: h'#13#10 +
    'Connection: close'#13#10#13#10);
  Server.ServeConnection(Connection, TIPEndPoint.Parse('192.0.2.7:50000'));
  var Text := Connection.Output;
  WriteLn(Target, ' -> ', Copy(Text, 1, Pos(#13#10, Text) - 1));
end;

procedure Put(const Path, Contents: string);
begin
  ForceDirectories(ExtractFileDir(Path));
  TFile.WriteAllText(Path, Contents);
  TFile.SetLastWriteInstant(Path, TInstant.Parse('2026-11-20T12:34:56.789Z'));
end;

procedure Attempt(const What: string; const Options: THttpFileHandlerOptions;
  const Root: string = 'site');
begin
  try
    THttpFileHandler.Create(Root, Options);
    WriteLn(What, ': no exception');
  except
    on E: Exception do
      WriteLn(What, ': ', E.ClassName, ': ', E.Message);
  end;
end;

begin
  Put('site/hello.txt', 'hello');
  Put('site/page.HTML', '<p>page</p>');
  Put('site/app.mjs', 'export {}');
  Put('site/data.bin', 'bin');
  Put('site/noext', 'x');
  Put('site/a b/ü.css', 'body {}');
  Put('site/docs/index.html', '<h1>docs</h1>');
  Put('site/docs/guide.md', '# guide');
  Put('site/empty/.keep', '');
  Put('site/list/z.txt', 'z');
  Put('site/list/A & <b>.txt', 'a');
  Put('site/list/sub/x.txt', 'x');
  Put('site/list/.hidden', 'secret');
  Put('site/list/.git/config', 'secret');
  Put('site/list/CON.txt', 'device');
  Put('site/.env', 'secret');
  Put('site/nul.txt', 'device');
  Put('outside.txt', 'outside');

  var Files := THttpFileHandler.Create('site');

  // A file: the media type from the extension, the validators, the length.
  Get(Files, '/hello.txt');
  Get(Files, '/page.HTML');
  Get(Files, '/app.mjs', 'HEAD');
  Status(Files, '/data.bin');
  Status(Files, '/noext');
  Get(Files, '/a%20b/%C3%BC.css');

  // Only GET and HEAD.
  Get(Files, '/hello.txt', 'POST');
  Get(Files, '/hello.txt', 'DELETE');

  // A directory: the redirect to the path with `/` (the query kept), the index file, 404 when
  // there is neither an index nor a listing, and a file asked for as a directory.
  Get(Files, '/docs?x=1');
  Get(Files, '/a%20b');
  Status(Files, '/docs/');
  Status(Files, '/');
  Status(Files, '/list/');
  Status(Files, '/hello.txt/');
  Status(Files, '/missing.txt');

  // The listing: directories first, names escaped, hidden and device names left out.
  var Opts := THttpFileHandlerOptions.Default;
  Opts.Listing := True;
  Opts.CacheControl := 'no-cache';
  var Listed := THttpFileHandler.Create('site', Opts);
  Get(Listed, '/list/');
  Get(Listed, '/');
  Status(Listed, '/empty/');
  Status(Listed, '/docs/');
  Get(Listed, '/hello.txt', 'HEAD');

  // Without an index file, a directory with index.html is listed.
  Opts.IndexFile := '';
  Status(THttpFileHandler.Create('site', Opts), '/docs/');

  // The parts that are refused, decoded or not; `.` and empty parts are dropped.
  var Targets: TArray<string> := [
    '/docs/../hello.txt', '/%2E%2E/outside.txt', '/..%2Foutside.txt', '/.env', '/list/.hidden',
    '/list/.git/config', '/list/%2Egit/config', '/hello.txt%00', '/docs%5Cguide.md',
    '/docs\guide.md', '/c:hello.txt', '/list/CON.txt', '/list/con.txt', '/nul.txt',
    '/LPT1', '/com9.tar.gz', '/./hello.txt', '//docs//guide.md', '/docs/./guide.md'];
  for var Target in Targets do
    Status(Files, Target);

  // A root that is missing or a file answers 404 on every request.
  Status(THttpFileHandler.Create('nowhere'), '/hello.txt');
  Status(THttpFileHandler.Create('outside.txt'), '/');
  Status(THttpFileHandler.Create('site/docs'), '/guide.md');
  Status(THttpFileHandler.Create('/work/site/'), '/hello.txt');

  // The checks of Create.
  Attempt('defaults', THttpFileHandlerOptions.Default);
  Attempt('empty root', THttpFileHandlerOptions.Default, '');
  var Names: TArray<string> := ['../index.html', 'a/index.html', '.index', 'NUL', 'a:b',
    'home.htm'];
  for var Name in Names do
  begin
    Opts := THttpFileHandlerOptions.Default;
    Opts.IndexFile := Name;
    Attempt('index ' + Name, Opts);
  end;
  Opts := THttpFileHandlerOptions.Default;
  Opts.CacheControl := 'max-age=60'#13#10'X-Evil: 1';
  Attempt('cache control', Opts);
  var Zero := Default(THttpFileHandlerOptions);
  WriteLn('zero: listing=', Zero.Listing, ' index=''', Zero.IndexFile, '''');
  Zero := THttpFileHandlerOptions.Default;
  WriteLn('default: listing=', Zero.Listing, ' index=''', Zero.IndexFile, ''' cache=''',
    Zero.CacheControl, '''');
end.
