// puy-test: test-net, clock=1795178096000000000, random=12345
program HttpClientRequests;

// THTTPClient against a THttpServer on the runner's loopback network: what the request carries
// (method, target, Host, User-Agent, the client's and the call's headers, the body with its
// Content-Length or chunked), what IHTTPResponse shows, a 4xx answer that is not an exception,
// the charsets ContentAsString reads, and a body written to the caller's stream.

uses
  System.SysUtils, System.Classes, Puy.Net.Sockets, Puy.Net.Http, Puy.Net.HttpServer,
  Puy.Net.HttpClient, Puy.Runtime, Puy.Tasks;

type
  // A stream that cannot seek, so the client sends it chunked.
  TOnce = class(TStream)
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

constructor TOnce.Create(const S: string);
begin
  inherited Create;
  FInner := TBytesStream.Create(TEncoding.UTF8.GetBytes(S));
end;

function TOnce.GetCanSeek: Boolean;
begin
  Result := False;
end;

function TOnce.Read(var Buffer: TBytes; Offset, Count: Integer): Integer;
begin
  Result := FInner.Read(Buffer, Offset, Count);
end;

function TOnce.Write(const Buffer: TBytes; Offset, Count: Integer): Integer;
begin
  raise EStreamError.Create('read-only');
end;

function TOnce.Seek(const Offset: Int64; Origin: TSeekOrigin): Int64;
begin
  raise EStreamError.Create('the stream cannot seek');
end;

function Handle(const Request: THttpServerRequest): THttpServerResponse;
begin
  if Request.Path = '/missing' then
    Exit(THttpServerResponse.Text('no such page', 404));
  if Request.Path = '/latin1' then
    Exit(THttpServerResponse.Bytes([$63, $61, $66, $E9], 'text/plain; charset=ISO-8859-1'));
  if Request.Path = '/utf16' then
    Exit(THttpServerResponse.Bytes([$41, 0, $42, 0], 'text/plain; Charset="UTF-16LE"'));
  if Request.Path = '/ascii' then
    Exit(THttpServerResponse.Bytes([$61, $E9], 'text/plain;charset=us-ascii'));
  if Request.Path = '/plain' then
    Exit(THttpServerResponse.Bytes(TEncoding.UTF8.GetBytes('ü'), 'application/octet-stream'));
  var Text := Request.Method + ' ' + Request.Target + #10;
  for var Header in Request.Headers do
    if Header.Name <> 'User-Agent' then
      Text := Text + '  ' + Header.Name + ': ' + Header.Value + #10;
  var Agent := Request.Headers.Value('User-Agent');
  if Agent = 'Puy/' + TRuntime.Version then
    Agent := 'Puy/<version>';
  Text := Text + '  User-Agent: ' + Agent + #10;
  Text := Text + '  body: ' + Request.ContentAsString;
  Result := THttpServerResponse.Text(Text).WithHeader('X-Answer', 'yes');
end;

procedure Show(const Response: IHTTPResponse);
begin
  var Version := 'HTTP/1.1';
  if Response.Version = THttpVersion.Http10 then
    Version := 'HTTP/1.0';
  WriteLn(Response.StatusCode, ' ', Response.StatusText, ' ', Version, ' mime=', Response.MimeType,
    ' charset=', Response.ContentCharSet, ' length=', Response.ContentLength, ' x-answer=',
    Response.HeaderValue('X-Answer'));
  WriteLn(Response.ContentAsString);
  WriteLn('--');
end;

begin
  var Server := THttpServer.Create(Handle);
  Server.Listen(TIPEndPoint.Parse('127.0.0.1:0'));
  Server.Listen(TIPEndPoint.Parse('[::1]:0'));
  var Running := TTask.Future(
    procedure
    begin
      Server.Run;
    end);
  var Base := 'http://' + Server.LocalEndPoints[0].ToString;
  var Base6 := 'http://' + Server.LocalEndPoints[1].ToString;

  var Client := THTTPClient.Create;
  WriteLn('defaults: ', Client.ConnectionTimeout, ' ', Client.SendTimeout, ' ',
    Client.ResponseTimeout, ' ', Client.HandleRedirects, ' ', Client.MaxRedirects, ' [',
    Client.Accept, '] [', Client.ContentType, '] ', Client.Limits.MaxBodySize);
  Show(Client.Get(Base + '/a/b?x=1&y=%20#fragment'));
  Show(Client.Get(Base6 + '?only=query'));

  // The client's headers, then the call's: a name in the call replaces the client's.
  Client.CustomHeaders['X-Client'] := 'one';
  Client.CustomHeaders['X-Both'] := 'client';
  Client.CustomHeaders['X-Gone'] := 'gone';
  Client.CustomHeaders['X-Gone'] := '';
  Client.Accept := 'text/plain';
  Client.UserAgent := 'Agent/1';
  WriteLn('custom: ', Client.CustomHeaders['x-client'], ' [', Client.CustomHeaders['X-Gone'], ']');
  var Headers := THttpHeaders.Create;
  Headers.Add('X-Both', 'call 1');
  Headers.Add('X-Both', 'call 2');
  Headers.Add('Host', 'ignored.test');
  Headers.Add('Content-Length', '99');
  Show(Client.Get(Base + '/headers', Headers));
  Client.UserAgent := 'Puy/' + TRuntime.Version;
  Client.Accept := '';
  Client.CustomHeaders['X-Client'] := '';
  Client.CustomHeaders['X-Both'] := '';

  // Bodies: a string, a stream that can seek (from its position), one that cannot (chunked),
  // and none. ContentType goes only with a body.
  Client.ContentType := 'text/plain; charset=utf-8';
  Show(Client.Post(Base + '/post', 'héllo'));
  var Seekable := TBytesStream.Create(TEncoding.UTF8.GetBytes('skip:rest'));
  Seekable.Position := 5;
  Show(Client.Put(Base + '/put', Seekable));
  Show(Client.Patch(Base + '/patch', TOnce.Create('streamed')));
  Show(Client.Execute('POST', Base + '/empty'));
  Show(Client.Delete(Base + '/delete'));
  Show(Client.Options(Base + '/options'));
  Client.ContentType := '';
  var Head := Client.Head(Base + '/head');
  WriteLn('HEAD: ', Head.StatusCode, ' length=', Head.ContentLength, ' body=[', Head.ContentAsString, ']');

  // A 4xx answer is a response, not an exception.
  Show(Client.Get(Base + '/missing'));

  // Charsets.
  Show(Client.Get(Base + '/utf16'));
  Show(Client.Get(Base + '/ascii'));
  Show(Client.Get(Base + '/plain'));
  var Latin1 := Client.Get(Base + '/latin1');
  try
    Latin1.ContentAsString;
  except
    on E: ENetHTTPClientException do
      WriteLn(E.ClassName, ': ', E.Message);
  end;
  WriteLn('bytes: ', Length(Latin1.ContentAsBytes), ' as UTF-8: ', Latin1.ContentAsString(TEncoding.UTF8));
  var Memory := Latin1.ContentStream;
  WriteLn('stream: ', Memory.Size, ' at ', Memory.Position);

  // The body written to the caller's stream.
  var Target := TBytesStream.Create;
  var Given := Client.Get(Base + '/given', Target);
  WriteLn('given: ', Given.StatusCode, ' same stream: ', Given.ContentStream = Target, ' size: ',
    Target.Size > 0);
  try
    Given.ContentAsString;
  except
    on E: EInvalidOperation do
      WriteLn(E.ClassName, ': ', E.Message);
  end;
  try
    Given.ContentAsBytes;
  except
    on E: EInvalidOperation do
      WriteLn(E.ClassName, ': ', E.Message);
  end;
  var Deleted := TBytesStream.Create;
  Client.Delete(Base + '/delete-into', Deleted);
  WriteLn('delete into: ', TEncoding.UTF8.GetString(Deleted.Bytes, 0, Deleted.Size));
  var Optioned := TBytesStream.Create;
  Client.Options(Base + '/options-into', Optioned);
  WriteLn('options into: ', TEncoding.UTF8.GetString(Optioned.Bytes, 0, Optioned.Size));

  Running.Cancel;
  try
    Running.Wait;
  except
    on ECanceledError do
      WriteLn('server stopped');
  end;
end.
