// puy-test: test-net, clock=1795178096000000000, random=12345
program HttpClientRedirects;

// How THTTPClient follows 301, 302, 303, 307 and 308: the method and body each keeps or
// drops, relative locations, MaxRedirects, HandleRedirects off, a body that cannot be sent
// again, the headers dropped for another origin, and locations it cannot follow.

uses
  System.SysUtils, System.Classes, Puy.Net.Sockets, Puy.Net.Http, Puy.Net.HttpServer,
  Puy.Net.HttpClient, Puy.Tasks;

type
  // A stream that cannot seek.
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

var
  Other: string;

// /to/<status>/<location> answers <status> with that Location (and the query); /loop/<n> goes to /loop/<n + 1> up to 11;
// /away goes to the other listener; /bad-location has a malformed Location; anything else describes the request.
function Handle(const Request: THttpServerRequest): THttpServerResponse;
begin
  var Path := Request.Path;
  if Copy(Path, 1, 4) = '/to/' then
  begin
    var Status := StrToInt(Copy(Path, 5, 3));
    var Location := Copy(Path, 9, Length(Path));
    if Request.Query <> '' then
      Location := Location + '?' + Request.Query;
    Exit(THttpServerResponse.Text('moved', Status).WithHeader('Location', Location));
  end;
  if (Copy(Path, 1, 6) = '/loop/') and (StrToInt(Copy(Path, 7, 9)) < 11) then
    Exit(THttpServerResponse.Redirect('/loop/' + IntToStr(StrToInt(Copy(Path, 7, 9)) + 1)));
  if Path = '/away' then
    Exit(THttpServerResponse.Redirect(Other + '/landed', 307));
  if Path = '/bad-location' then
    Exit(THttpServerResponse.Redirect('/a%zz'));
  if Path = '/no-location' then
    Exit(THttpServerResponse.Empty(302));
  var Text := Request.Method + ' ' + Request.Target + ' via ' + Request.Headers.Value('Host') +
    ' body=' + Request.ContentAsString;
  var Names: TArray<string> := ['Authorization', 'Cookie', 'Proxy-Authorization', 'X-Kept',
    'Content-Type'];
  for var Name in Names do
    if Request.Headers.Contains(Name) then
      Text := Text + ' ' + Name + '=' + Request.Headers.Value(Name);
  Result := THttpServerResponse.Text(Text);
end;

procedure Show(const Response: IHTTPResponse);
begin
  WriteLn(Response.StatusCode, ' ', Response.ContentAsString);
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
  Other := 'http://' + Server.LocalEndPoints[1].ToString;
  var Client := THTTPClient.Create;
  Client.ContentType := 'text/plain';

  WriteLn('-- the method and the body');
  var Statuses: TArray<Integer> := [301, 302, 303, 307, 308];
  for var Status in Statuses do
  begin
    Write(Status, ' POST: ');
    Show(Client.Post(Base + '/to/' + IntToStr(Status) + '//done', 'data'));
    Write(Status, ' PUT: ');
    Show(Client.Put(Base + '/to/' + IntToStr(Status) + '//done', 'data'));
    Write(Status, ' HEAD: ');
    var Head := Client.Head(Base + '/to/' + IntToStr(Status) + '//done');
    WriteLn(Head.StatusCode, ' length=', Head.ContentLength);
  end;

  WriteLn('-- relative locations');
  Show(Client.Get(Base + '/to/302/../../a/b/c?x=1'));

  WriteLn('-- MaxRedirects');
  Show(Client.Get(Base + '/loop/1'));
  try
    Client.Get(Base + '/loop/0');
  except
    on E: ENetHTTPClientException do
      WriteLn(E.ClassName, ': ', E.Message);
  end;
  Client.MaxRedirects := 0;
  try
    Client.Get(Base + '/loop/0');
  except
    on E: ENetHTTPClientException do
      WriteLn(E.ClassName, ': ', E.Message);
  end;
  Client.MaxRedirects := 10;

  WriteLn('-- HandleRedirects off, no Location, a body that cannot be sent again');
  Client.HandleRedirects := False;
  var Moved := Client.Get(Base + '/to/301//done');
  WriteLn(Moved.StatusCode, ' Location=', Moved.HeaderValue('Location'), ' ', Moved.ContentAsString);
  Client.HandleRedirects := True;
  Show(Client.Get(Base + '/no-location'));
  Show(Client.Post(Base + '/to/307//done', TOnce.Create('once')));
  Show(Client.Post(Base + '/to/303//done', TOnce.Create('once')));

  WriteLn('-- another origin');
  var Secrets := THttpHeaders.Create;
  Secrets.Add('Authorization', 'Basic eDp5');
  Secrets.Add('Cookie', 'a=b');
  Secrets.Add('Proxy-Authorization', 'Basic eDp5');
  Secrets.Add('X-Kept', 'kept');
  Show(Client.Get(Base + '/to/302//done', Secrets));
  Show(Client.Get(Base + '/away', Secrets));
  // To the other origin and back: the first origin gets them again.
  Show(Client.Get(Base + '/to/307/' + Other + '/to/307/' + Base + '/back', Secrets));
  Client.CustomHeaders['Authorization'] := 'Bearer t';
  Show(Client.Get(Base + '/away'));
  Client.CustomHeaders['Authorization'] := '';

  WriteLn('-- locations it cannot follow');
  var Locations: TArray<string> := ['/to/302/ftp://example.test/x', '/to/302/http:no-host',
    '/bad-location'];
  for var Location in Locations do
    try
      Client.Get(Base + Location);
    except
      on E: ENetHTTPClientException do
        WriteLn(E.ClassName, ': ', E.Message);
    end;

  Running.Cancel;
  try
    Running.Wait;
  except
    on ECanceledError do
      WriteLn('server stopped');
  end;
end.
