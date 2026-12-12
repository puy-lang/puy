program HttpService;

// A small HTTP service and a client talking to it over the loopback interface:
// THttpServer with one handler that routes on the method and the path, query parameters,
// request bodies, cookies, redirects and status codes, THTTPClient with its cookie jar, and a
// graceful Shutdown that lets Run return.

uses
  Puy.Net.Http,
  Puy.Net.HttpClient,
  Puy.Net.HttpServer,
  Puy.Net.Sockets,
  Puy.Tasks,
  System.Classes,
  System.SysUtils;

type
  // The state of the service. The handler runs in one task per connection, but all the tasks
  // run in turns on the same isolate, so plain fields need no lock.
  TNotesService = class(TRefObject)
  private
    FNotes: TStringList;
    FVisits: Integer;
    function ListNotes: THttpServerResponse;
    function AddNote(const Request: THttpServerRequest): THttpServerResponse;
  public
    constructor Create;
    destructor Destroy; override;
    function Handle(const Request: THttpServerRequest): THttpServerResponse;
  end;

constructor TNotesService.Create;
begin
  inherited Create;
  FNotes := TStringList.Create;
end;

destructor TNotesService.Destroy;
begin
  FNotes.Free;
  inherited;
end;

function TNotesService.ListNotes: THttpServerResponse;
begin
  var Text := '';
  for var I := 0 to FNotes.Count - 1 do
    Text := Text + Format('%d. %s', [I + 1, FNotes[I]]) + #10;
  Result := THttpServerResponse.Text(Text);
end;

function TNotesService.AddNote(const Request: THttpServerRequest): THttpServerResponse;
begin
  var Note := Request.ContentAsString.Trim;
  if Note = '' then
    Exit(THttpServerResponse.Text('the note is empty', 400));
  FNotes.Add(Note);
  Result := THttpServerResponse.Text('added #' + IntToStr(FNotes.Count), 201).WithHeader(
    'Location',
    '/notes/' + IntToStr(FNotes.Count)
  );
end;

function TNotesService.Handle(const Request: THttpServerRequest): THttpServerResponse;
begin
  if Request.Path = '/' then
    Exit(THttpServerResponse.Redirect('/hello'));
  if Request.Path = '/hello' then
  begin
    // The visitor's own counter travels in a cookie; the server keeps the total.
    Inc(FVisits);
    var Seen := 0;
    for var Pair in Request.Headers.Value('Cookie').Split([';']) do
      if Pair.Trim.StartsWith('seen=') then
        Seen := StrToIntDef(Pair.Trim.Substring(5), 0);
    Inc(Seen);
    var Name := Request.QueryParam('name');
    if Name = '' then
      Name := 'stranger';
    Exit(
      THttpServerResponse.Text(
        Format('Hello, %s! (your visit %d, %d in total)', [Name, Seen, FVisits])
      ).WithHeader('Set-Cookie', 'seen=' + IntToStr(Seen) + '; Path=/')
    );
  end;
  if Request.Path = '/notes' then
  begin
    if Request.Method = 'GET' then
      Exit(ListNotes);
    if Request.Method = 'POST' then
      Exit(AddNote(Request));
    Exit(THttpServerResponse.Text('method not allowed', 405).WithHeader('Allow', 'GET, POST'));
  end;
  Result := THttpServerResponse.Text('no such page: ' + Request.Path, 404);
end;

procedure Show(const Title: string; const Response: IHTTPResponse);
begin
  WriteLn(Format('%-22s %d %s', [Title, Response.StatusCode, Response.StatusText]));
  for var Line in Response.ContentAsString.Trim.Split([#10]) do
    WriteLn('    ', Line);
end;

begin
  var Service := TNotesService.Create;
  var Server := THttpServer.Create(Service.Handle);
  // Port 0 asks the OS for a free port; LocalEndPoints tells which one it chose.
  Server.Listen(TIPEndPoint.Create(TIPAddress.Loopback, 0));
  Server.OnResponse :=
      procedure(Request: THttpServerRequest; Info: THttpServerResponseInfo)
      begin
        WriteLn(Format('  [server] %s %s -> %d', [Request.Method, Request.Target, Info.Status]));
      end;
  var Base := 'http://' + Server.LocalEndPoints[0].ToString;
  WriteLn('serving on ', Base);

  // Run accepts connections until Shutdown; it runs in a task of its own.
  var Running := TTask.Future(
    procedure
    begin
      Server.Run;
    end
  );

  var Client := THTTPClient.Create;
  Client.UserAgent := 'notes-example';
  Show('GET / (redirected)', Client.Get(Base + '/'));
  Show('GET /hello?name=Puy', Client.Get(Base + '/hello?name=Puy'));
  Show('POST /notes', Client.Post(Base + '/notes', 'buy milk'));
  Show('POST /notes', Client.Post(Base + '/notes', 'write more examples'));
  Show('POST /notes (empty)', Client.Post(Base + '/notes', '   '));
  Show('GET /notes', Client.Get(Base + '/notes'));
  Show('DELETE /notes', Client.Delete(Base + '/notes'));
  Show('GET /missing', Client.Get(Base + '/missing'));

  // A second client has its own cookie jar, so its visit count starts again.
  var Other := THTTPClient.Create;
  Show('GET /hello (other)', Other.Get(Base + '/hello'));
  for var Cookie in Client.CookieManager.AllCookies do
    WriteLn('first client''s cookie: ', Cookie.Name, '=', Cookie.Value);

  // Shutdown stops accepting, lets the requests in progress finish, and Run returns.
  Server.Shutdown;
  Running.Wait;
  WriteLn('server stopped');
end.
