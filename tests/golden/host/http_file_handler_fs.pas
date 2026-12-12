// puy-test: clock=1795178096000000000, random=12345
program HttpFileHandlerFs;

// THttpFileHandler.Create(FS, Root) serves the files of the file system it was given, not of the
// one installed at the request: the host's files are not seen, a directory redirects, a missing
// file is 404, and the entity tag of a file with a time is weak and answers If-None-Match. A nil
// file system is EArgumentException.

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

// Writes the status line, the fields that tell about the file, and the body; returns the
// entity tag.
function Show(const Handler: THttpHandler; const Target: string; const Fields: string = ''): string;
begin
  Result := '';
  var Server := THttpServer.Create(Handler);
  var Connection := TDuplex.Create('GET ' + Target + ' HTTP/1.1'#13#10'Host: h'#13#10 + Fields +
    'Connection: close'#13#10#13#10);
  Server.ServeConnection(Connection, TIPEndPoint.Parse('192.0.2.7:50000'));
  var Text := Connection.Output;
  var Lines := Text.Split([#13#10]);
  Write(Target, ' -> ', Lines[0]);
  for var Line in Lines do
    if Line.StartsWith('ETag: ') or Line.StartsWith('Location: ') or
      Line.StartsWith('Content-Type: ') then
    begin
      Write(' | ', Line);
      if Line.StartsWith('ETag: ') then
        Result := Copy(Line, 7, Length(Line));
    end;
  WriteLn(' | "', Copy(Text, Pos(#13#10#13#10, Text) + 4, Length(Text)), '"');
end;

begin
  // The files of the memory file system, written through it while it is installed
  var Memory: IFileSystem := TMemoryFileSystem.Create;
  TFileSystem.Install(Memory);
  TDirectory.CreateDirectory('site/docs');
  TFile.WriteAllText('site/hello.txt', 'hello');
  TFile.WriteAllText('site/docs/index.html', '<p>docs</p>');
  TFileSystem.Uninstall;

  var Files := THttpFileHandler.Create(Memory, 'site');
  // Another file system installed afterwards is not the handler's
  TFileSystem.Install(TMemoryFileSystem.Create);
  TDirectory.CreateDirectory('site');
  TFile.WriteAllText('site/hello.txt', 'installed');
  TFile.WriteAllText('site/other.txt', 'installed');
  var Tag := Show(Files, '/hello.txt');
  Show(Files, '/other.txt');
  Show(Files, '/docs');
  Show(Files, '/docs/');
  Show(Files, '/missing.txt');
  Show(Files, '/../site/hello.txt');
  Show(Files, '/hello.txt', 'If-None-Match: ' + Tag + #13#10);
  TFileSystem.Uninstall;

  try
    THttpFileHandler.Create(nil, 'site');
  except
    on E: EArgumentException do
      WriteLn(E.ClassName, ': ', E.Message);
  end;
end.
