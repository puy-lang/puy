// puy-test: clock=1795178096000000000, random=12345
program HttpServerResponses;

// The kinds of THttpServerResponse and how the server frames them: the length of a body that
// has one, chunked or until the close for one that has not, no body for HEAD, 204 and 304,
// and the headers the server sets.

uses
  System.SysUtils, System.Classes, Puy.Net.Sockets, Puy.Net.Http, Puy.Net.HttpServer;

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

// Serves Input on a connection in memory and prints what the server wrote, a line per line
// of the answer.
procedure Serve(const Server: THttpServer; const Input: string);
begin
  var Connection := TDuplex.Create(Input);
  Server.ServeConnection(Connection, TIPEndPoint.Parse('192.0.2.7:50000'));
  var Text := Connection.Output;
  if Text = '' then
    WriteLn('(no answer)')
  else
    WriteLn(StringReplace(Text, #13#10, '|'#10, [TReplaceFlag.rfReplaceAll]));
  WriteLn('--');
end;

type
  // A stream that cannot tell its size.
  TOneWay = class(TStream)
  private
    FInner: TBytesStream;
  protected
    function GetCanSeek: Boolean; override;
  public
    constructor Create(const S: string);
    function Read(var Buffer: TBytes; Offset, Count: Integer): Integer; override;
    function Write(const Buffer: TBytes; Offset, Count: Integer): Integer; override;
    function Seek(const Offset: Int64; Origin: TSeekOrigin): Int64; override;
  end;

constructor TOneWay.Create(const S: string);
begin
  inherited Create;
  FInner := TBytesStream.Create(TEncoding.UTF8.GetBytes(S));
end;

function TOneWay.GetCanSeek: Boolean;
begin
  Result := False;
end;

function TOneWay.Read(var Buffer: TBytes; Offset, Count: Integer): Integer;
begin
  Result := FInner.Read(Buffer, Offset, Count);
end;

function TOneWay.Write(const Buffer: TBytes; Offset, Count: Integer): Integer;
begin
  raise EStreamError.Create('read-only');
end;

function TOneWay.Seek(const Offset: Int64; Origin: TSeekOrigin): Int64;
begin
  raise EStreamError.Create('the stream cannot seek');
end;

function Answer(const Path: string): THttpServerResponse;
begin
  if Path = '/text' then
    Exit(THttpServerResponse.Text('héllo', 201));
  if Path = '/html' then
    Exit(THttpServerResponse.Html('<p>hi</p>'));
  if Path = '/bytes' then
    Exit(THttpServerResponse.Bytes(TEncoding.UTF8.GetBytes('raw'), 'application/octet-stream'));
  if Path = '/bytes-untyped' then
    Exit(THttpServerResponse.Bytes(nil, ''));
  if Path = '/stream' then
  begin
    // Sent from the position to the end.
    var Stream := TBytesStream.Create(TEncoding.UTF8.GetBytes('0123456789'));
    Stream.Position := 4;
    Exit(THttpServerResponse.Stream(Stream, 'text/plain'));
  end;
  if Path = '/one-way' then
    Exit(THttpServerResponse.Stream(TOneWay.Create('unknown length'), 'text/plain'));
  if Path = '/writer' then
    Exit(THttpServerResponse.Writer(
      procedure(Body: TStream)
      begin
        Body.WriteText('part 1, ');
        Body.WriteText('part 2');
      end, 'text/plain'));
  if Path = '/empty' then
    Exit(THttpServerResponse.Empty);
  if Path = '/empty-200' then
    Exit(THttpServerResponse.Empty(200));
  if Path = '/not-modified' then
    Exit(THttpServerResponse.Text('ignored', 304));
  if Path = '/empty-304' then
    Exit(THttpServerResponse.Empty(304));
  if Path = '/redirect' then
    Exit(THttpServerResponse.Redirect('/elsewhere?x=1'));
  if Path = '/headers' then
  begin
    // WithHeader replaces a header of the same name; the server decides the framing and
    // keeps a Date the handler set.
    Result := THttpServerResponse.Text('x')
      .WithHeader('content-type', 'text/csv')
      .WithHeader('X-Trace', 'a')
      .WithHeader('Content-Length', '99')
      .WithHeader('Transfer-Encoding', 'gzip')
      .WithHeader('Date', 'Thu, 01 Jan 1970 00:00:00 GMT');
    Result.Headers.Add('Set-Cookie', 'a=1');
    Result.Headers.Add('Set-Cookie', 'b=2');
    Result.Status := 418;
    Exit;
  end;
  Result := THttpServerResponse.Text('not found', 404);
end;

procedure Check(const What: string; const Action: TProc);
begin
  try
    Action();
    WriteLn(What, ': no exception');
  except
    on E: Exception do
      WriteLn(What, ': ', E.ClassName, ': ', E.Message);
  end;
end;

begin
  var Server := THttpServer.Create(
    function(const Request: THttpServerRequest): THttpServerResponse
    begin
      Result := Answer(Request.Path);
    end);
  var Paths: TArray<string> := ['/text', '/html', '/bytes', '/bytes-untyped', '/stream', '/one-way',
    '/writer', '/empty', '/empty-200', '/not-modified', '/empty-304', '/redirect', '/headers'];
  for var Path in Paths do
    Serve(Server, 'GET ' + Path + ' HTTP/1.1'#13#10'Host: h'#13#10'Connection: close'#13#10#13#10);

  // HEAD sends the head of the answer to GET with no body: the length when it is known.
  Paths := ['/text', '/one-way', '/writer'];
  for var Path in Paths do
    Serve(Server, 'HEAD ' + Path + ' HTTP/1.1'#13#10'Host: h'#13#10'Connection: close'#13#10#13#10);

  // Empty(304) has no body to delimit, so HTTP/1.0 keep-alive still works without a length.
  Serve(Server, 'GET /empty-304 HTTP/1.0'#13#10'Connection: keep-alive'#13#10#13#10);

  // To HTTP/1.0, a body of unknown length ends with the connection.
  Serve(Server, 'GET /writer HTTP/1.0'#13#10'Connection: keep-alive'#13#10#13#10);

  // The status of an answer is from 200 to 599; the stream and the procedure are not nil.
  Check('Text 199', procedure begin THttpServerResponse.Text('x', 199); end);
  Check('Empty 600', procedure begin THttpServerResponse.Empty(600); end);
  Check('Status 101', procedure begin THttpServerResponse.Empty.Status := 101; end);
  Check('Stream nil', procedure begin THttpServerResponse.Stream(nil, 'text/plain'); end);
  Check('Writer nil', procedure begin THttpServerResponse.Writer(nil, 'text/plain'); end);
  Check('WithHeader', procedure begin THttpServerResponse.Empty.WithHeader('Bad Name', 'x'); end);
end.
